package io.github.varitras.denoncontrol.settings

import io.github.varitras.denoncontrol.tiles.ForeignTile
import io.github.varitras.denoncontrol.tiles.HomePage
import io.github.varitras.denoncontrol.tiles.HomePages
import io.github.varitras.denoncontrol.tiles.PageId
import io.github.varitras.denoncontrol.tiles.Tile
import io.github.varitras.denoncontrol.tiles.TileKind
import io.github.varitras.denoncontrol.tiles.TileSize
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** [key] is the name in the settings. */
enum class Brightness(val key: String) {
    System("system"),
    Light("light"),
    Dark("dark")
}

/** Where the accent colour comes from; [key] is the name in the settings. */
enum class AccentSource(val key: String) {
    Blue("blue"),
    Turquoise("turquoise"),
    Green("green"),
    Olive("olive"),
    Amber("amber"),
    Red("red"),
    Pink("pink"),
    Violet("violet"),
    Wallpaper("wallpaper")
}

/** What the pages are tinted in; [key] is the name in the settings. */
enum class Background(val key: String) {
    BlueGrey("blueGrey"),
    Neutral("neutral"),

    /** In the hue of the accent. */
    Tinted("tinted"),

    /** Black, or white in light colours. */
    Plain("plain")
}

/** Which start page the app opens with; [key] is the name in the settings. */
enum class OpeningPage(val key: String) {
    /** The one that suits the source. */
    Source("source"),

    /** The one shown last. */
    Last("last"),
    Cinema("cinema"),
    Music("music")
}

/** How the user set up the start pages and the look of the app. */
data class HomeSettings(
    val pages: HomePages = HomePages(),
    /** The page shown last. */
    val page: PageId = PageId.Cinema,
    /** Turns to the page that suits a new source. */
    val followsSource: Boolean = true,
    /** The music page and the player take their accent colour from the cover. */
    val takesCoverColour: Boolean = true,
    val brightness: Brightness = Brightness.System,
    val accent: AccentSource = AccentSource.Blue,
    val background: Background = Background.BlueGrey,
    val opening: OpeningPage = OpeningPage.Source
)

private const val PAGES = "pages"
private const val PAGE = "page"
private const val FOLLOWS_SOURCE = "followsSource"
private const val TAKES_COVER_COLOUR = "takesCoverColour"
private const val BRIGHTNESS = "brightness"
private const val ACCENT = "accent"
private const val BACKGROUND = "background"
private const val OPENING = "opening"
private const val ID = "id"
private const val NAME = "name"
private const val IS_HIDDEN = "hidden"
private const val TILES = "tiles"
private const val KIND = "kind"
private const val SIZE = "size"

private val JSONArray.objects get() = List(length(), ::getJSONObject)

private fun String.asSize(kind: TileKind) = kind.sizes.find { it.asText() == this }

private fun TileSize.asText() = "${width}x$height"

@Throws(JSONException::class)
internal fun homeSettingsOf(saved: JSONObject): HomeSettings {
    val usual = HomeSettings()
    val savedPages = saved.optionalArray(PAGES)?.objects.orEmpty().associateBy { it.getString(ID) }
    val pages = usual.pages.pages.map { page ->
        savedPages[page.id.key]?.takeIf { page.id.hasTiles }?.let { pageOf(page.id, it) } ?: page
    }
    return HomeSettings(
        pages = HomePages(pages).reachable(),
        page = PageId.entries.find { it.key == saved.optString(PAGE) } ?: usual.page,
        followsSource = saved.optBoolean(FOLLOWS_SOURCE, usual.followsSource),
        takesCoverColour = saved.optBoolean(TAKES_COVER_COLOUR, usual.takesCoverColour),
        brightness = Brightness.entries.find { it.key == saved.optString(BRIGHTNESS) } ?: usual.brightness,
        accent = AccentSource.entries.find { it.key == saved.optString(ACCENT) } ?: usual.accent,
        background = Background.entries.find { it.key == saved.optString(BACKGROUND) } ?: usual.background,
        opening = OpeningPage.entries.find { it.key == saved.optString(OPENING) } ?: usual.opening
    )
}

private fun pageOf(id: PageId, saved: JSONObject): HomePage {
    val tiles = mutableListOf<Tile>()
    val foreign = mutableListOf<ForeignTile>()
    saved.getJSONArray(TILES).objects.forEachIndexed { index, entry ->
        val kind = TileKind.entries.find { it.key == entry.getString(KIND) }
        val size = kind?.let { entry.getString(SIZE).asSize(it) }
        when {
            kind == null || size == null -> foreign += ForeignTile(index, entry.toString())
            tiles.none { it.kind == kind } -> tiles += Tile(kind, size)
        }
    }
    val name = saved.optString(NAME).ifEmpty { null }
    return HomePage(id, tiles, name, saved.optBoolean(IS_HIDDEN), foreign)
}

/** Writes into [saved], where everything this version does not know stays as it is. */
internal fun HomeSettings.writeTo(saved: JSONObject) {
    val before = saved.optJSONArray(PAGES)?.objects.orEmpty()
    val known = PageId.entries.map { it.key }
    val written = pages.ofTiles.map { page ->
        val entry = before.find { it.getString(ID) == page.id.key } ?: JSONObject()
        entry.put(ID, page.id.key).put(NAME, page.name).put(IS_HIDDEN, page.isHidden).put(TILES, tilesOf(page))
    }
    saved.put(PAGES, JSONArray(written + before.filterNot { it.getString(ID) in known }))
    saved.put(PAGE, page.key)
    saved.put(FOLLOWS_SOURCE, followsSource)
    saved.put(TAKES_COVER_COLOUR, takesCoverColour)
    saved.put(BRIGHTNESS, brightness.key)
    saved.put(ACCENT, accent.key)
    saved.put(BACKGROUND, background.key)
    saved.put(OPENING, opening.key)
}

private fun tilesOf(page: HomePage): JSONArray {
    val entries = page.tiles.mapTo(mutableListOf()) { tile ->
        JSONObject().put(KIND, tile.kind.key).put(SIZE, tile.size.asText())
    }
    page.foreign.forEach { entries.add(it.index.coerceAtMost(entries.size), JSONObject(it.saved)) }
    return JSONArray(entries)
}

/** `null` when there is none; something else in its place is damage. */
internal fun JSONObject.optionalArray(name: String): JSONArray? = if (has(name)) getJSONArray(name) else null

/** `null` when there is none; something else in its place is damage. */
internal fun JSONObject.optionalObject(name: String): JSONObject? = if (has(name)) getJSONObject(name) else null
