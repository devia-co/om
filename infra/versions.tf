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
    hcloud = {
      source  = "hetznercloud/hcloud"
      version = "1.72.0"
    }
    # Generates SSH keys and passwords, so no person ever picks or copies one.
    tls = {
      source  = "hashicorp/tls"
      version = "4.4.2"
    }
    github = {
      source  = "integrations/github"
      version = "6.13.0"
    }
    random = {
      source  = "hashicorp/random"
      version = "3.9.1"
    }
  }
}

# Credentials come from environment variables set by ./tf, never from files:
# B2_APPLICATION_KEY_ID and B2_APPLICATION_KEY, NEON_API_KEY and HCLOUD_TOKEN.
provider "b2" {}

provider "neon" {}

provider "hcloud" {}

# Signed in as the account that drives the repository, with the token the
# `gh` command already holds for it (see `infra/tf`).
provider "github" {
  owner = "devia-co"
}
