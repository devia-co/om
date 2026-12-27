# Where the files behind the facts live: recorded audio now, images later.
# Files are stored under a name derived from their content (ADR 0004).

resource "b2_bucket" "blobs_prod" {
  bucket_name = "om-blobs-prod"
  bucket_type = "allPrivate"

  default_server_side_encryption {
    mode      = "SSE-B2"
    algorithm = "AES256"
  }

  # Object Lock capability on, with no default retention: nothing is locked
  # today, and retention can be turned on later without a new bucket
  # (ADR 0013). Leaving retention off also keeps real deletion possible, which
  # a person asking for their data to be removed will need.
  file_lock_configuration {
    is_file_lock_enabled = true
  }

  lifecycle {
    prevent_destroy = true
  }
}

# For trying the backend by hand against real B2. Never used by tests, which
# do not write to Backblaze at all. May be emptied at any time.
resource "b2_bucket" "blobs_dev" {
  bucket_name = "om-blobs-dev"
  bucket_type = "allPrivate"

  default_server_side_encryption {
    mode      = "SSE-B2"
    algorithm = "AES256"
  }
}

# The key the production backend uses. It can add and read files in the
# production bucket and nothing else: no deleting, no other bucket, no keys.
# Immutability of files is therefore enforced by Backblaze, not by our code.
resource "b2_application_key" "backend_prod" {
  key_name     = "om-backend-prod"
  bucket_ids   = [b2_bucket.blobs_prod.bucket_id]
  capabilities = ["listBuckets", "listFiles", "readFiles", "writeFiles"]
}

resource "b2_application_key" "backend_dev" {
  key_name     = "om-backend-dev"
  bucket_ids   = [b2_bucket.blobs_dev.bucket_id]
  capabilities = ["listBuckets", "listFiles", "readFiles", "writeFiles", "deleteFiles"]
}
