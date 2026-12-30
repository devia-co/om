# The key that signs the Android app's builds. Android installs a new build
# over an old one only when the same key signed both, so the key has to
# outlive any one CI run. It is made here, kept in the state like the other
# secrets, and handed to GitHub Actions as two secrets (ADR 0047).

resource "tls_private_key" "android_signing" {
  algorithm = "RSA"
  rsa_bits  = 3072
}

# What Android checks is the key, not who vouches for it: a certificate the
# key signs for itself is what every Android app carries.
resource "tls_self_signed_cert" "android_signing" {
  private_key_pem = tls_private_key.android_signing.private_key_pem

  subject {
    common_name  = "om"
    organization = "devia"
  }

  # Thirty years. A new certificate for the same key still installs over
  # the old app, so the end of this one costs nothing.
  validity_period_hours = 262800
  allowed_uses          = ["digital_signature"]
}

resource "github_actions_secret" "android_signing_key" {
  repository      = "om"
  secret_name     = "ANDROID_SIGNING_KEY"
  plaintext_value = tls_private_key.android_signing.private_key_pem_pkcs8
}

resource "github_actions_secret" "android_signing_certificate" {
  repository      = "om"
  secret_name     = "ANDROID_SIGNING_CERTIFICATE"
  plaintext_value = tls_self_signed_cert.android_signing.cert_pem
}
