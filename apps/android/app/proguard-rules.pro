# The engine is called through JNA, which finds classes, fields and callbacks by name at run time.
-keep class com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.** { public *; }
-keep class * implements com.sun.jna.** { *; }
-dontwarn java.awt.**
-dontwarn com.sun.jna.**

# UniFFI's generated bindings (records, callbacks, the error types) cross the same boundary.
-keep class uniffi.** { *; }

# Services, activities and the keyboard are named in the manifest (kept by the default rules); their Compose UI
# needs nothing extra.
