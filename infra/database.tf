# Postgres on Neon. Frankfurt, to be close to the server (Hetzner, Germany)
# and to the files (Backblaze, Amsterdam). The region cannot be changed later.
#
# The account also holds an older, unrelated project called "om" (London,
# created by hand in 2025). This configuration does not touch it.

variable "neon_org_id" {
  description = "Neon organisation that owns the project."
  type        = string
  default     = "org-gentle-violet-88281769"
}

resource "neon_project" "om" {
  name       = "om-log"
  org_id     = var.neon_org_id
  region_id  = "aws-eu-central-1"
  pg_version = 18

  # The database, and the role that owns it. Migrations run as the owner.
  database_name = "om"
  database_user = "om_owner"

  branch = {
    name = "production"
  }

  lifecycle {
    prevent_destroy = true
  }
}

# The role the backend connects as, om_app, is deliberately not declared here.
# A role created through Neon's API becomes a member of neon_superuser and may
# write to every table whatever the grants say, which would defeat the rule
# that the application cannot change facts. The first database migration
# creates it in plain SQL instead, with no privileges beyond its grants
# (ADR 0018).
