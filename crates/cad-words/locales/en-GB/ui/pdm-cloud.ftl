### Text of crates/cad-ui/src/pdm_cloud.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in cloud_refused, passed to Some
ui-pdm-cloud-paste-your-digitalocean-api-token = Paste your DigitalOcean API token
# in cloud_refused, passed to Some
ui-pdm-cloud-type-the-domain-people-will-reach = Type the domain people will use to connect
# in cloud_refused, passed to Some
ui-pdm-cloud-name-your-organisation = Name your organisation
# in cloud_refused, passed to Some
ui-pdm-cloud-type-your-name = Type your name
# in cloud_refused, passed to Some
ui-pdm-cloud-type-your-email = Type your email
# in cloud_refused, passed to Some
ui-pdm-cloud-choose-a-password-of-at-least = Choose a password of at least 8 characters
# in cloud_refused, passed to Some
ui-pdm-cloud-the-passwords-are-not-the-same = The passwords do not match
# in cloud_build_waits, passed to then_some
ui-pdm-cloud-waits-for-the-servers-image-to = The server cannot be created until its image has been published. Nothing has been created in DigitalOcean.
# in pdm_cloud_command, passed to unwrap_or
ui-pdm-cloud-an-organisation = an organisation
# in pdm_cloud_command, passed to Err
ui-pdm-cloud-signed-in-to-org-sign-out = You are signed in to { $org }. Sign out first to set up a new server.
# in pdm_cloud_command, passed to Err
ui-pdm-cloud-it-is-being-built-wait-for = The server is being built. Wait until it finishes, or close this window.
# in pdm_cloud_command, passed to say_status
ui-pdm-cloud-what-it-made-stays-in-your = Everything it created stays in your DigitalOcean account until you delete it there.
# in pdm_cloud_command
ui-pdm-cloud-these-choices-cannot-be-changed-part = These choices cannot be changed, because part of this { -pdm } server was already created in your DigitalOcean account with them. To choose again, go Back, choose Forget It, and delete the server in DigitalOcean.
# in pdm_cloud_command, passed to Err
ui-pdm-cloud-pdm-cloud-nothing-to-other = pdm.cloud: there is no { $other }
# in cloud_keychain, passed to pdm_say_failed
ui-pdm-cloud-the-keychain-did-not-keep-the = The setup code could not be saved in the keychain. Keep this window open until setup is finished.
# in cloud_build, passed to Err
ui-pdm-cloud-wait-for-the-keychain-the-setup = Reading the setup code from the keychain. Wait a moment.
# in cloud_build, passed to was
ui-pdm-cloud-the-domain-must-stay-d-the = The domain must stay { $d }, because the server in your DigitalOcean account was created for it. To use another domain, go Back, choose Forget It, and delete the server in DigitalOcean.
# in cloud_build, passed to was
ui-pdm-cloud-the-server-already-made-in-your = The server in your DigitalOcean account was created without a domain. To use one, go Back, choose Forget It, and delete the server in DigitalOcean.
# in cloud_build, passed to Err
ui-pdm-cloud-the-setup-code-of-the-server = The setup code of the earlier server is not in the keychain. Delete that server in your DigitalOcean account, then use Forget It and start again.
# in cloud_build, passed to fixed_clock
ui-pdm-cloud-volastra-scripted = { -app } (scripted)
# in harness_cloud, passed to say_status
ui-pdm-cloud-the-recorded-dns-record-is-in = The recorded DNS record is ready
# in harness_cloud, passed to say_status
ui-pdm-cloud-build-it-runs-the-recorded-cloud = Build It uses the recorded cloud, so nothing is created in DigitalOcean
# in harness_cloud, passed to Err
ui-pdm-cloud-a-build-is-running-let-it = a build is running. Wait for it to stop.
# in harness_cloud, passed to Err
ui-pdm-cloud-no-recorded-build-to-point = there is no recorded build
