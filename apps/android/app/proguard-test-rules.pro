# For the end-to-end tests' own build, which is shrunk along with the app.

# A testing library is annotated with a class that only exists where code is
# compiled, not on a phone. Nothing calls it there.
-dontwarn javax.lang.model.element.Modifier

# The tests themselves are kept whole, with their names and annotations.
# Shrunk and renamed like the app, the test runner found no test in them,
# ran nothing, and called that a pass.
-keep class co.devia.om.** { *; }
-keepattributes *Annotation*,InnerClasses,EnclosingMethod,Signature
