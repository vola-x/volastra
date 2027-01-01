### Text of crates/pdm-cloud/src/cloud.rs. Each message's comment names the
### function it is in and where it shows.

# CloudError::text, under the step that failed or the token's field. $why: the system's own words
pdm-cloud-cloud-digitalocean-could-not-be-reached = DigitalOcean could not be reached: { $why }
# CloudError::text, under the step that failed or the token's field. $why: DigitalOcean's own words
pdm-cloud-cloud-digitalocean-refused-the-token = DigitalOcean refused the token: { $why }
# CloudError::text, under the step that failed or the token's field. $why: DigitalOcean's own words
pdm-cloud-cloud-the-token-does-not-allow-this = The DigitalOcean token does not allow this: { $why }
# CloudError::text, under the step that failed or the token's field. $what: the call, or pdm-cloud-digitalocean-creating-the-spaces-bucket; $message: DigitalOcean's own words
pdm-cloud-cloud-digitalocean-responded-with = DigitalOcean responded with { $status } to { $what }: { $message }
