terraform {
  required_version = "~> 1.17"

  # Exact versions: an upgrade is a deliberate change, reviewed like any other.
  required_providers {
    b2 = {
      source  = "Backblaze/b2"
      version = "0.15.0"
    }
    # Neon's own provider. It is still in beta, so read its changelog before
    # changing this version.
    neon = {
      source  = "neondatabase/neon"
      version = "0.19.0-beta.5"
    }
  }
}

# Credentials come from environment variables set by ./tf, never from files:
# B2_APPLICATION_KEY_ID and B2_APPLICATION_KEY, and NEON_API_KEY.
provider "b2" {}

provider "neon" {}
