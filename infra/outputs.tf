output "neon_project_id" {
  value = neon_project.om.id
}

output "neon_production_branch_id" {
  value = neon_project.om.branch.id
}

output "database_host" {
  description = "Direct connection host of the production database."
  value       = neon_project.om.primary_compute.host
}

output "database_host_pooler" {
  description = "Pooled connection host of the production database."
  value       = neon_project.om.primary_compute.host_pooler
}

output "blobs_bucket_prod" {
  value = b2_bucket.blobs_prod.bucket_name
}

output "blobs_bucket_dev" {
  value = b2_bucket.blobs_dev.bucket_name
}

output "backend_prod_key_id" {
  value = b2_application_key.backend_prod.application_key_id
}

output "backend_dev_key_id" {
  value = b2_application_key.backend_dev.application_key_id
}

# The secret halves of the keys. Marked sensitive so Terraform never prints
# them; read one with `./tf output -raw <name>` into a variable, not a terminal.
output "backend_prod_key" {
  value     = b2_application_key.backend_prod.application_key
  sensitive = true
}

output "backend_dev_key" {
  value     = b2_application_key.backend_dev.application_key
  sensitive = true
}

output "server_address" {
  description = "The server's public IPv4 address: what the DNS record for om.devia.co points at."
  value       = hcloud_primary_ip.om.ip_address
}

output "server_host_key" {
  description = "The server's SSH identity, as a known_hosts line."
  value       = "${hcloud_primary_ip.om.ip_address} ${trimspace(tls_private_key.host.public_key_openssh)}"
}

output "admin_private_key" {
  description = "For infra/ssh. Do not print."
  value       = tls_private_key.admin.private_key_openssh
  sensitive   = true
}
