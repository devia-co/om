# Run once, before anything else: creates the bucket that holds the state of
# the main configuration in infra/.
#
# This small configuration keeps its own state in a local file that is not
# committed. If that file is lost, nothing breaks: the bucket still exists and
# can be re-attached with `../tf import b2_bucket.state <bucket id>`.

terraform {
  required_version = "~> 1.17"

  required_providers {
    b2 = {
      source  = "Backblaze/b2"
      version = "0.15.0"
    }
  }
}

provider "b2" {}

resource "b2_bucket" "state" {
  bucket_name = "om-terraform-state"
  bucket_type = "allPrivate"

  default_server_side_encryption {
    mode      = "SSE-B2"
    algorithm = "AES256"
  }

  lifecycle {
    prevent_destroy = true
  }
}

output "state_bucket_id" {
  value = b2_bucket.state.bucket_id
}
