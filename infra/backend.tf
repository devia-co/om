# Terraform's state (its record of what exists, which includes secrets) lives
# in a private Backblaze B2 bucket, reached through B2's S3-compatible API.
# The bucket itself is created by infra/bootstrap, because it has to exist
# before this configuration can be initialised.
terraform {
  backend "s3" {
    bucket = "om-terraform-state"
    key    = "om.tfstate"
    region = "eu-central-003"

    endpoints = {
      s3 = "https://s3.eu-central-003.backblazeb2.com"
    }

    # B2 is not AWS: skip the checks that only make sense against AWS.
    skip_credentials_validation = true
    skip_region_validation      = true
    skip_metadata_api_check     = true
    skip_requesting_account_id  = true
    skip_s3_checksum            = true
  }
}
