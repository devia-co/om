# What must stay whole when the release build leaves out what looks unused.

# The Kotlin code UniFFI writes to call the shared core, and the library it
# calls through (JNA). Both find classes, fields and methods by name while
# the app runs, which the shrinker cannot see.
-keep class co.devia.om.core.** { *; }
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
# JNA can draw windows on a desktop; Android has none of that.
-dontwarn java.awt.**
