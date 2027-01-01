### Text of crates/cad-ui/src/pdm_cloud_delete.rs. Each message's comment names
### the function it is in and where it shows.

# in cloud_delete_refused, Delete Everything's tooltip until the name is typed
ui-pdm-cloud-delete-type-org-to-confirm = Type { $org } to confirm
# in pdm_cloud_delete_command, in the status bar after Forget It
ui-pdm-cloud-delete-what-it-made-stays = { -app } no longer keeps track of this server. Check in DigitalOcean that everything is deleted.
# in pdm_cloud_delete_command, a command that is not one
ui-pdm-cloud-delete-nothing-to-other = pdm.cloud_delete: there is no { $other }
# in cloud_delete_open, passed to Err
ui-pdm-cloud-delete-this-computer-did-not-set-it-up = This server was not set up from this computer. Delete it in DigitalOcean.
# in cloud_delete_open, passed to Err
ui-pdm-cloud-delete-nothing-was-created = Nothing was created in your DigitalOcean account
# in cloud_delete_tick, in the status bar when the dialog was closed meanwhile
ui-pdm-cloud-delete-the-cloud-server-is-deleted = The cloud server is deleted
# in cloud_delete_tick, when the dialog was closed meanwhile
ui-pdm-cloud-delete-the-cloud-server-was-not-deleted = Part of the cloud server could not be deleted, and is still billed. Open Set Up in the Cloud to delete it.
