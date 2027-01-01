### Text of crates/pdm-cloud/src/engine.rs. Each message's comment names the
### function it is in and where it shows.

# Start::label, a button. $product: Docker Desktop
pdm-cloud-engine-open-product = Open { $product }
# Start::label, a button. $product: Docker
pdm-cloud-engine-start-product = Start { $product }
# Start::run, under the card that says the engine must be started. $why: the system's own words
pdm-cloud-engine-product-could-not-be-opened = { $product } could not be opened: { $why }
# not_started, under the card that says the engine must be started. $service: a name to type
pdm-cloud-engine-this-desktop-cannot-ask-for-a-password = This desktop cannot ask for an administrator's password. Run sudo systemctl start { $service } in a terminal.
# not_started, under the card that says the engine must be started
pdm-cloud-engine-starting-product-needs-a-password = { $product } was not started. Starting it needs an administrator's password.
# not_started, under the card that says the engine must be started
pdm-cloud-engine-product-took-too-long = { $product } took too long to start. Try again.
# not_started, under the card that says the engine must be started. $command: to type as it is
pdm-cloud-engine-product-could-not-be-started-run = { $product } could not be started. Run { $command } in a terminal to see why.
# not_started, under the card that says the engine must be started. $why: the system's own words
pdm-cloud-engine-product-could-not-be-started = { $product } could not be started: { $why }
# Allow::title, on the card that says the account must be let in
pdm-cloud-engine-log-out-and-back-in = Log out of this computer and back in
# Allow::title, on the card that says the account must be let in
pdm-cloud-engine-your-account-must-be-allowed = Your account must be allowed to use { $name }
# Allow::line, on the card that says the account must be let in, over the command
pdm-cloud-engine-run-this-in-a-terminal = Run this in a terminal, then log out of this computer and back in.
# Allow::line, on the card that says the account must be let in
pdm-cloud-engine-your-account-can-use-name-after = Your account can use { $name } after that. If this shows again, restart the computer.
# Allow::line, on the card that says the account must be let in on Windows
pdm-cloud-engine-quit-it-there-or-join-docker-users = If another account on this computer has { $name } open, quit it there. Otherwise, ask an administrator of this computer to add your account to the docker-users group, then sign out of Windows and back in.
# Allow::line, on the card that says the account must be let in on Windows
pdm-cloud-engine-quit-it-there-or-ask = If another account on this computer has { $name } open, quit it there. Otherwise, ask an administrator of this computer.
# Allow::line, on the card that says the account must be let in
pdm-cloud-engine-ask-an-administrator = Ask an administrator of this computer.
# Allow::note, on the card that says the account must be let in
pdm-cloud-engine-accounts-in-the-group = Accounts in the { $group } group have an administrator's access to this computer.
# Allow::sentence, a message where there is no card. $command: to type as it is
pdm-cloud-engine-your-account-must-be-allowed-run = Your account must be allowed to use { $name }. Run { $command } in a terminal, then log out of this computer and back in.
# Allow::sentence, a message where there is no card. $how: one of the lines above
pdm-cloud-engine-your-account-must-be-allowed-how = Your account must be allowed to use { $name }. { $how }
# Allow::sentence, a message where there is no card. $how: pdm-cloud-engine-your-account-can-use-name-after
pdm-cloud-engine-log-out-and-back-in-how = Log out of this computer and back in. { $how }
