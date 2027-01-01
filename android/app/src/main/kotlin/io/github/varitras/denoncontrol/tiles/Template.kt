package io.github.varitras.denoncontrol.tiles

/** Ready-made contents for a page. */
enum class Template(val tiles: List<Tile>) {
    CoverAndData(
        listOf(
            Tile(TileKind.NowPlaying, TileSize(4, 2)),
            Tile(TileKind.Sound, TileSize(2, 2)),
            Tile(TileKind.Picture, TileSize(2, 2)),
            Tile(TileKind.Sources, TileSize(4, 1)),
            Tile(TileKind.SoundMode, TileSize(4, 1))
        )
    ),
    LargeCover(
        listOf(
            Tile(TileKind.NowPlaying, TileSize(4, 4)),
            Tile(TileKind.InAndOut, TileSize(4, 1)),
            Tile(TileKind.Sources, TileSize(4, 1))
        )
    ),
    DataSheet(
        listOf(
            Tile(TileKind.NowPlaying, TileSize(4, 1)),
            Tile(TileKind.InAndOut, TileSize(4, 3)),
            Tile(TileKind.RoomCorrection, TileSize(2, 1)),
            Tile(TileKind.History, TileSize(2, 2)),
            Tile(TileKind.SoundMode, TileSize(2, 1)),
            Tile(TileKind.Sources, TileSize(4, 1))
        )
    ),
    Cinema(
        listOf(
            Tile(TileKind.Sound, TileSize(2, 2)),
            Tile(TileKind.Picture, TileSize(2, 2)),
            Tile(TileKind.Remote, TileSize(2, 2)),
            Tile(TileKind.RoomCorrection, TileSize(2, 1)),
            Tile(TileKind.SoundMode, TileSize(2, 1)),
            Tile(TileKind.Sources, TileSize(4, 1)),
            Tile(TileKind.QuickSelect, TileSize(4, 1))
        )
    ),
    Music(
        listOf(
            Tile(TileKind.NowPlaying, TileSize(4, 4)),
            Tile(TileKind.Sources, TileSize(4, 1)),
            Tile(TileKind.SampleRate, TileSize(2, 1)),
            Tile(TileKind.Channels, TileSize(2, 1))
        )
    ),

    /** What the signal page shows in tables, as tiles. */
    Engineering(
        listOf(
            Tile(TileKind.Channels, TileSize(2, 1)),
            Tile(TileKind.SampleRate, TileSize(2, 1)),
            Tile(TileKind.Resolution, TileSize(2, 1)),
            Tile(TileKind.Hdr, TileSize(1, 1)),
            Tile(TileKind.ColourDepth, TileSize(1, 1)),
            Tile(TileKind.RoomCorrection, TileSize(2, 1)),
            Tile(TileKind.SoundMode, TileSize(2, 1)),
            Tile(TileKind.History, TileSize(4, 2)),
            Tile(TileKind.Sources, TileSize(4, 1))
        )
    )
}
