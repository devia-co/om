# The server: one Hetzner Cloud machine running the backend container behind
# Caddy, at a public address that stays the same when the machine is replaced.
# See ADR 0022.

locals {
  server_location = "fsn1" # Falkenstein, Germany
  server_name     = "om.devia.co"
}

# --- Keys and passwords, generated here so nobody picks or copies one -------

# The server's own SSH identity. Generated here, not on the machine, so it
# survives replacing the machine and infra/ssh knows in advance whom to trust.
resource "tls_private_key" "host" {
  algorithm = "ED25519"
}

# For the owner's Mac to administer the server (infra/ssh).
resource "tls_private_key" "admin" {
  algorithm = "ED25519"
}

# The application role's database password. Letters and digits only: the
# backend refuses anything else (see backend/src/db.rs).
resource "random_password" "app_database" {
  length  = 40
  special = false
}

# --- Address and firewall ---------------------------------------------------

# Kept when the server is destroyed, so the DNS record never has to change.
resource "hcloud_primary_ip" "om" {
  name        = "om"
  type        = "ipv4"
  location    = local.server_location
  auto_delete = false

  lifecycle {
    prevent_destroy = true
  }
}

variable "ssh_open" {
  description = <<-EOT
    Whether the firewall lets SSH in. Nothing needs it day to day: deploys do
    not use SSH. It has to be true while Terraform creates or replaces the
    server, because Terraform copies the settings in over SSH. infra/ssh opens
    it for the length of a session and closes it afterwards.
  EOT
  type        = bool
  default     = false
}

resource "hcloud_firewall" "om" {
  name = "om"

  rule {
    description = "HTTP: certificate checks and redirects to HTTPS"
    direction   = "in"
    protocol    = "tcp"
    port        = "80"
    source_ips  = ["0.0.0.0/0", "::/0"]
  }
  rule {
    description = "HTTPS"
    direction   = "in"
    protocol    = "tcp"
    port        = "443"
    source_ips  = ["0.0.0.0/0", "::/0"]
  }
  # Closed unless asked for: see the variable.
  dynamic "rule" {
    for_each = var.ssh_open ? [1] : []
    content {
      description = "SSH, keys only: the owner's Mac administering the server"
      direction   = "in"
      protocol    = "tcp"
      port        = "22"
      source_ips  = ["0.0.0.0/0", "::/0"]
    }
  }
}

# --- The machine ------------------------------------------------------------

resource "hcloud_ssh_key" "admin" {
  name       = "om-admin"
  public_key = tls_private_key.admin.public_key_openssh
}

locals {
  # What the machine does on its first boot. No database or storage secret is
  # in here: those are copied in afterwards (terraform_data.server_settings).
  cloud_config = {
    package_update  = true
    package_upgrade = true
    packages        = ["docker.io", "curl"]

    # Passwords never work over SSH; only keys do.
    ssh_pwauth      = false
    ssh_deletekeys  = true
    ssh_genkeytypes = ["ed25519"]
    ssh_keys = {
      ed25519_private = tls_private_key.host.private_key_openssh
      ed25519_public  = tls_private_key.host.public_key_openssh
    }

    # The server's own files (scripts, services) are not written here but
    # copied in afterwards, with the settings: what is written at first boot
    # can only be changed by replacing the machine.
    runcmd = [
      "install --directory --mode 0700 /etc/om /var/lib/om",
    ]
  }
}

resource "hcloud_server" "om" {
  name        = "om"
  server_type = "cx23" # 2 shared vCPU, 4 GB: the cheapest with 4 GB (ADR 0014)
  image       = "ubuntu-26.04"
  location    = local.server_location
  ssh_keys    = [hcloud_ssh_key.admin.id]
  user_data   = "#cloud-config\n${yamlencode(local.cloud_config)}"

  firewall_ids = [hcloud_firewall.om.id]

  public_net {
    ipv4_enabled = true
    ipv4         = hcloud_primary_ip.om.id
    ipv6_enabled = false
  }

  lifecycle {
    # user_data is read once, when the machine first boots. Hetzner can only
    # change it by destroying the machine, which would be pointless: nothing
    # reads it again. A new machine gets the current text.
    ignore_changes = [user_data]
  }
}

# --- Settings with secrets, copied onto the machine over SSH -----------------

# The owner role's connection address, read from Neon for the length of one
# run. Being ephemeral, it is never written to Terraform's state.
ephemeral "neon_connection_uri" "owner" {
  project_id = neon_project.om.id
  branch_id  = neon_project.om.branch.id
  database   = neon_project.om.database_name
  role       = neon_project.om.database_user
}

# Lets the server download the backend's image from GitHub's registry, which
# is private. A token the owner makes by hand on GitHub, able to read packages
# and nothing else, kept in the Keychain and passed in by ./tf. Ephemeral: it
# is not written to Terraform's state.
variable "registry_token" {
  type      = string
  sensitive = true
  ephemeral = true
}

# Lets the server ask Claude what pictures show (ADR 0058). A key the owner
# makes by hand in the Claude Console, kept in the Keychain and passed in by
# ./tf. Empty while there is none: the server then reads no pictures.
# Ephemeral: it is not written to Terraform's state.
variable "reader_key" {
  type      = string
  sensitive = true
  ephemeral = true
  default   = ""
}

locals {
  registry_user = "zesantos"

  # What the serving container gets: the application role and the storage
  # key that cannot delete.
  # The server's own files: the update script, the services and Caddy's
  # configuration. Copied onto the machine by `server_settings` below, and
  # copied again whenever one of them changes.
  server_files = {
    "/usr/local/bin/om-update"               = file("${path.module}/server/om-update")
    "/etc/systemd/system/om-update.service"  = file("${path.module}/server/om-update.service")
    "/etc/systemd/system/om-update.timer"    = file("${path.module}/server/om-update.timer")
    "/etc/systemd/system/om-backend.service" = file("${path.module}/server/om-backend.service")
    "/etc/systemd/system/om-caddy.service"   = file("${path.module}/server/om-caddy.service")
    "/etc/caddy/Caddyfile"                   = file("${path.module}/server/Caddyfile")
  }

  app_settings = join("\n", [
    "OM_LISTEN=0.0.0.0:8080",
    "OM_DATABASE_URL=postgres://om_app:${random_password.app_database.result}@${neon_project.om.primary_compute.host}/${neon_project.om.database_name}?sslmode=verify-full",
    "OM_BLOB_ENDPOINT=https://s3.eu-central-003.backblazeb2.com",
    "OM_BLOB_REGION=eu-central-003",
    "OM_BLOB_BUCKET=${b2_bucket.blobs_prod.bucket_name}",
    "OM_BLOB_KEY_ID=${b2_application_key.backend_prod.application_key_id}",
    "OM_BLOB_KEY=${b2_application_key.backend_prod.application_key}",
    "",
  ])
}

resource "terraform_data" "server_settings" {
  # Copied again when the machine is replaced, or when the application's
  # settings or one of the server's files change. After changing the owner
  # role's password in Neon, the registry token or the reader's key, run
  # `./tf apply -var ssh_open=true -replace=terraform_data.server_settings`.
  triggers_replace = [
    hcloud_server.om.id,
    sha256(local.app_settings),
    sha256(jsonencode(local.server_files)),
  ]

  connection {
    type        = "ssh"
    host        = hcloud_primary_ip.om.ip_address
    user        = "root"
    private_key = tls_private_key.admin.private_key_openssh
    host_key    = tls_private_key.host.public_key_openssh
  }

  # Wait for the first boot to finish installing things.
  provisioner "remote-exec" {
    inline = [
      "cloud-init status --wait >/dev/null",
      "install --directory /etc/caddy",
    ]
  }

  # The server's own files. One block each: Terraform cannot loop here.
  provisioner "file" {
    content     = local.server_files["/usr/local/bin/om-update"]
    destination = "/usr/local/bin/om-update"
  }
  provisioner "file" {
    content     = local.server_files["/etc/systemd/system/om-update.service"]
    destination = "/etc/systemd/system/om-update.service"
  }
  provisioner "file" {
    content     = local.server_files["/etc/systemd/system/om-update.timer"]
    destination = "/etc/systemd/system/om-update.timer"
  }
  provisioner "file" {
    content     = local.server_files["/etc/systemd/system/om-backend.service"]
    destination = "/etc/systemd/system/om-backend.service"
  }
  provisioner "file" {
    content     = local.server_files["/etc/systemd/system/om-caddy.service"]
    destination = "/etc/systemd/system/om-caddy.service"
  }
  provisioner "file" {
    content     = local.server_files["/etc/caddy/Caddyfile"]
    destination = "/etc/caddy/Caddyfile"
  }

  # Read by the serving container.
  provisioner "file" {
    content     = local.app_settings
    destination = "/etc/om/app.env"
  }

  # Read only by om-update, for the two steps that need the database owner.
  # The serving container never sees it.
  provisioner "file" {
    content = join("\n", [
      "OM_DATABASE_URL=${ephemeral.neon_connection_uri.owner.uri}",
      "OM_APP_PASSWORD=${random_password.app_database.result}",
      "",
    ])
    destination = "/etc/om/owner.env"
  }

  # Read by the serving container. Empty without a key, which the backend
  # takes as "do not read pictures".
  provisioner "file" {
    content     = var.reader_key == "" ? "" : "ANTHROPIC_API_KEY=${var.reader_key}\n"
    destination = "/etc/om/reader.env"
  }

  provisioner "file" {
    content     = var.registry_token
    destination = "/etc/om/registry-token"
  }

  # Sign Docker in to the registry, and only then start checking for new
  # versions, so the first check finds everything in place.
  provisioner "remote-exec" {
    inline = [
      "chmod 0600 /etc/om/app.env /etc/om/owner.env /etc/om/reader.env /etc/om/registry-token",
      "docker login ghcr.io --username ${local.registry_user} --password-stdin < /etc/om/registry-token",
      "rm /etc/om/registry-token",
      "chmod 0755 /usr/local/bin/om-update",
      # Where om-update keeps the speech model, and the setting that names
      # it, which om-update fills in once the model is on disk. The service
      # needs both to exist.
      "install --directory --mode 0755 /var/lib/om/models",
      "touch /etc/om/whisper.env",
      "systemctl daemon-reload",
      "systemctl enable om-backend",
      "systemctl enable --now om-caddy",
      # Only if it is running: before the first deploy there is no image.
      "systemctl try-restart om-backend",
      "systemctl enable --now om-update.timer",
    ]
  }
}
