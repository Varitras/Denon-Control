package io.github.varitras.denoncontrol.tiles

/** Columns and rows of the grid. */
data class TileSize(val width: Int, val height: Int)

/** What a tile shows. The first of its [sizes] is the one a new tile gets, [key] its name in the settings. */
enum class TileKind(val key: String, vararg sizes: TileSize) {
    NowPlaying("nowPlaying", TileSize(4, 2), TileSize(4, 4), TileSize(2, 2), TileSize(4, 1)),
    Sound("sound", TileSize(2, 2), TileSize(2, 1)),
    Picture("picture", TileSize(2, 2), TileSize(2, 1)),
    InAndOut("inAndOut", TileSize(4, 3), TileSize(4, 2), TileSize(4, 1)),

    /** Keeps the key of the speaker plan it replaced, so that pages saved with that one stay valid. */
    Remote("speakers", TileSize(2, 2), TileSize(4, 3)),
    Sources("sources", TileSize(4, 1), TileSize(2, 1)),
    SoundMode("soundMode", TileSize(4, 1), TileSize(2, 1)),
    RoomCorrection("roomCorrection", TileSize(2, 1), TileSize(4, 1)),
    Zone2("zone2", TileSize(2, 1), TileSize(1, 1)),
    History("history", TileSize(4, 2), TileSize(2, 2)),
    QuickSelect("quickSelect", TileSize(4, 1), TileSize(2, 2)),
    Resolution("resolution", TileSize(2, 1), TileSize(1, 1)),
    Hdr("hdr", TileSize(2, 1), TileSize(1, 1)),
    SampleRate("sampleRate", TileSize(2, 1), TileSize(1, 1)),
    Channels("channels", TileSize(2, 1), TileSize(1, 1)),
    ColourDepth("colourDepth", TileSize(2, 1), TileSize(1, 1)),
    Sleep("sleep", TileSize(1, 1), TileSize(2, 1));

    val sizes: List<TileSize> = sizes.toList()
}

/** One tile of a page, which holds each kind once at most. */
data class Tile(val kind: TileKind, val size: TileSize = kind.sizes.first()) {
    /** The same tile in the next of its sizes. */
    fun resized() = copy(size = kind.sizes[(kind.sizes.indexOf(size) + 1) % kind.sizes.size])
}
