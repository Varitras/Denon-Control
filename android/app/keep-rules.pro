# Called from Rust by name.
-keep, includedescriptorclasses class org.rustls.platformverifier.** { *; }

# JNA finds classes, fields and callbacks by reflection, and the generated bindings are built on it.
-keep class com.sun.jna.** { *; }
-keep class io.github.varitras.denoncontrol.core.** { *; }
-dontwarn java.awt.**
