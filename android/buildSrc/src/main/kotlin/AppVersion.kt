/** The version in `android/VERSION`, for example `0.1.04`. */
class AppVersion(private val text: String) {
    val name: String = text.trim()

    /** What Android compares: 0.1.04 becomes 104. */
    val code: Int = run {
        val parts = requireNotNull(FORM.matchEntire(name)) { "android/VERSION is not like 0.1.04: $name" }
        val (major, minor, patch) = parts.destructured
        major.toInt() * MAJOR_WEIGHT + minor.toInt() * MINOR_WEIGHT + patch.toInt()
    }

    private companion object {
        /** The patch has two digits, and the minor number may not have more either. */
        val FORM = Regex("""(\d+)\.(\d{1,2})\.(\d{2})""")
        const val MAJOR_WEIGHT = 10_000
        const val MINOR_WEIGHT = 100
    }
}
