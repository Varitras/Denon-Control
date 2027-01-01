package io.github.varitras.denoncontrol.ui.more

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class LicencesTest {
    private val assets = ApplicationProvider.getApplicationContext<Context>().assets

    @Test
    fun `a licence begins with its name and those who use it, its paragraphs follow`() {
        val list = "Third-party licences\n\n== MIT License ==\nring 1.0\nuniffi 2.0\n\n\n" +
            "    Permission is hereby granted, free of charge, to any person\n    obtaining a copy.\n\n====\n"
        val expected = listOf(
            LicenceEntry(null, "Third-party licences"),
            LicenceEntry("MIT License", "ring 1.0\nuniffi 2.0"),
            LicenceEntry(null, "Permission is hereby granted, free of charge, to any person obtaining a copy."),
            LicenceEntry(null, "====")
        )
        assertEquals(expected, rustLicences(list))
    }

    @Test
    fun `parts are listed once, by name, one without a licence of its own as such`() {
        val apache = """"spdxLicenses":[{"name":"Apache License 2.0"}]"""
        val own = """"unknownLicenses":[{"name":null,"url":"https://example.org/licence"}]"""
        val list = """[{"artifactId":"b","name":"Bee","version":"2",$apache},
            {"artifactId":"b-android","name":"Bee","version":"2",$apache},
            {"artifactId":"a","version":"1"},{"artifactId":"c","name":"Cee","version":"3",$own}]"""
        val expected = listOf(
            LicenceEntry("a 1", null),
            LicenceEntry("Bee 2", "Apache License 2.0"),
            LicenceEntry("Cee 3", "https://example.org/licence")
        )
        assertEquals(expected, kotlinLicences(list))
    }

    @Test
    fun `both lists are in the app and can be read`() {
        val rust = LicenceList.Rust.read(assets)
        assertTrue(rust.any { it.name == "Mozilla Public License 2.0" && "uniffi" in it.text.orEmpty() })
        assertFalse("codes in place of quotation marks", rust.any { "&quot;" in it.text.orEmpty() })
        assertTrue(LicenceList.Kotlin.read(assets).any { it.name.orEmpty().startsWith("Compose") })
    }
}
