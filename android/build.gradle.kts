plugins {
    alias(libs.plugins.android.application) apply false
    // Android brings its own Kotlin; naming the plugin here only sets which version.
    alias(libs.plugins.kotlin.android) apply false
    alias(libs.plugins.kotlin.compose) apply false
    alias(libs.plugins.licensee) apply false
}
