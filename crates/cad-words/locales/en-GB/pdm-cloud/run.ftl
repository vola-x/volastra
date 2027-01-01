### Text of crates/pdm-cloud/src/run.rs. Each message's comment names the
### function it is in and where it shows.

# stopped, under the step that failed. $part: what it was doing (download, database, program, name, or other)
pdm-cloud-run-setup-stopped = Setup stopped on the server while { $part ->
    [download] downloading { -pdm }
    [database] starting the database
    [program] starting { -pdm }
    [name] waiting for the domain
   *[other] starting up
 }
# delete_setup_key, under the step that failed
pdm-cloud-run-the-temporary-key-could-not-be-deleted = The temporary key that made the Spaces bucket could not be deleted from your DigitalOcean account. Choose Retry to delete it.
# steps, under the step that failed
pdm-cloud-run-the-database-took-too-long = The database took too long to start
# steps, under the step that failed
pdm-cloud-run-no-address-was-reserved = DigitalOcean did not reserve an address for the server
# steps, under the step that failed
pdm-cloud-run-the-server-took-too-long = The server took too long to start
# steps, under the step that failed. $log: a file on the server
pdm-cloud-run-the-server-did-not-respond = The server did not respond after it was set up. Its setup log is { $log }.
# steps, under the step that failed
pdm-cloud-run-a-certificate-could-not-be-created = A certificate could not be created. Check that the DNS record points to the server.
