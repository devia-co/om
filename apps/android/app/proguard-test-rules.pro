# For the end-to-end tests' own build, which is shrunk along with the app.

# A testing library is annotated with a class that only exists where code is
# compiled, not on a phone. Nothing calls it there.
-dontwarn javax.lang.model.element.Modifier
