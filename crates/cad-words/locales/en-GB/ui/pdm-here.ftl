### Text of crates/cad-ui/src/pdm_here.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in here_waits, passed to Some
ui-pdm-here-looking-for-a-container-engine-for = Looking for a container engine for { -pdm }
# in here_waits, passed to Some
ui-pdm-here-requires-rancher-desktop = Requires Rancher Desktop
# in here_waits, passed to Some
ui-pdm-here-waits-for-the-imbrex-servers-image = The { -pdm } server's image has not been published yet
# in pdm_here, passed to unwrap_or
ui-pdm-here-an-organisation = an organisation
# in pdm_here, passed to Err
ui-pdm-here-signed-in-to-org-sign-out = You are signed in to { $org }. Sign out first to set up a new server.
# in pdm_here, passed to Err
ui-pdm-here-it-is-being-set-up-back = Setup has started. Use Back first to change who can connect.
# in pdm_here, passed to Err
ui-pdm-here-pdm-set-up-reach-this-or = pdm.set_up reach must be "this" or "network"
# in pdm_here, passed to Err
ui-pdm-here-it-is-being-set-up-wait = Setup is running. Wait until it finishes.
# in pdm_here, passed to Err
ui-pdm-here-start-your-container-engine-then-try = Start your container engine, then try again
# in pdm_here, passed to Err
ui-pdm-here-it-stopped-unexpectedly = The setup stopped unexpectedly
# in pdm_here, passed to Err
ui-pdm-here-pdm-set-up-nothing-to-other = pdm.set_up: there is no { $other }
# in here_refused, passed to Some
ui-pdm-here-name-the-organisation-a-team-a = Type a name for the organisation. It can be a team, a company or your own name.
# in here_refused, passed to Some
ui-pdm-here-type-your-name-for-your-account = Type your name for your account
# in here_refused, passed to Some
ui-pdm-here-type-your-email-you-sign-in = Type your email. You will use it to sign in on other computers.
# in here_refused, passed to Some
ui-pdm-here-choose-a-password-of-at-least = Choose a password of at least 8 characters
# in here_refused, passed to Some
ui-pdm-here-type-this-computers-address-on-your = Type this computer's address on your network, such as { $scripted_address }
# in here_go, passed to ok_or
ui-pdm-here-this-computer-has-no-home-folder = This computer does not have a home folder
# in here_go, passed to fixed_clock
ui-pdm-here-volastra-scripted = { -app } (scripted)
# in here_go
ui-pdm-here-no-imbrex-server-image-is-here = There is no { -pdm } server image on this computer. Build one with scripts/server-image.sh.
# in here_go, passed to Err
ui-pdm-here-no-container-engine-answers = No container engine is responding
# in here_go, passed to Failed
ui-pdm-here-the-server-did-not-answer-at = The server at { $address } did not respond within 3 minutes
# in pdm_here_server
ui-pdm-here-wait-for-the-local-imbrex-server = Wait for the local { -pdm } server to finish starting.
# in pdm_here_server
ui-pdm-here-wait-for-the-local-imbrex-server-2 = Wait for the local { -pdm } server to finish stopping.
# in pdm_here_server
ui-pdm-here-wait-for-the-local-imbrex-server-3 = Wait for the local { -pdm } server to finish updating.
# in pdm_here_server, passed to Update
ui-pdm-here-updating-imbrex = Updating { -pdm }…
# in pdm_here_server, passed to else
ui-pdm-here-starting-imbrex = Starting { -pdm }…
# in pdm_here_server, passed to Err
ui-pdm-here-this-server-runs-in-expected-start = This server runs in { $expected }. Start { $expected }, then try again.
# in pdm_here_server
ui-pdm-here-starting-product = Starting { $product }…
# in pdm_here_server
ui-pdm-here-start-product = Start { $product }
# in pdm_here_server, passed to Err
ui-pdm-here-product-did-not-start-within-4 = { $product } did not start within 4 minutes.
# in pdm_here_server, passed to Err
ui-pdm-here-name-must-be-started-first = { $name } must be started first.
# in pdm_here_server
ui-pdm-here-no-container-engine-is-installed-imbrex = No container engine is installed. { -pdm } needs one to run.
# in pdm_here_delete
ui-pdm-here-wait-for-the-local-imbrex-server-4 = Wait for the local { -pdm } server to be deleted.
# in pdm_here_delete, passed to Err
ui-pdm-here-this-server-runs-in-expected-start-2 = This server runs in { $expected }. Start { $expected }, then try again. Nothing was deleted.
# in pdm_here_delete, passed to Err
ui-pdm-here-name-must-be-started-first-nothing = { $name } must be started first. Nothing was deleted.
# in pdm_here_delete, passed to Err
ui-pdm-here-name-nothing-was-deleted = { $name }. Nothing was deleted.
# in pdm_here_delete, passed to Err
ui-pdm-here-no-container-engine-is-installed-nothing = No container engine is installed. Nothing was deleted.
# in pdm_here_delete, passed to Err
ui-pdm-here-deleting-the-server-failed = Deleting the server failed
