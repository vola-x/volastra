### Text of crates/cad-ui/src/app_update.rs: the app's own updates, in its toasts
### and where a command is refused. The dialog's own is in app-update-views.ftl.

# toast: a new version is downloaded. $version is "v0.1.2"
ui-app-update-volastra-is-ready-to-install = { -app } { $version } is ready to install
# under it
ui-app-update-restart-when-it-suits-you = Restart when it suits you. You can save your work first.
# under it instead, where the Imbrex server does not work with the new version
ui-app-update-installing-it-disables-sync = Installing this version disables sync until the { -pdm } server is updated
# the toast's button and the app menu's row: quits, installs the new version and opens it
ui-app-update-restart-to-update = Restart to Update
# the toast's second button, and the dialog's: what changed in the new version
ui-app-update-whats-new = What's New
# toast and dialog title: a new version this copy of the app cannot install itself
ui-app-update-volastra-is-available = { -app } { $version } is available
# under it: macOS runs the app from where it was downloaded
ui-app-update-move-volastra-to-applications = To update, move { -app } to your Applications folder and open it from there
# under it: the folder belongs to another account
ui-app-update-this-account-cannot-change-the-folder = Your account cannot change the folder { -app } is installed in. Ask an administrator to install the new version.
# under it: unpacked and never installed
ui-app-update-this-copy-cannot-update-itself = This copy of { -app } was not installed, so it cannot update itself. Download the new version and install it.
# the toast's button, and the dialog's: opens the release's web page
ui-app-update-download = Download…
# toast, the first time the new version opens
ui-app-update-volastra-was-updated-to = { -app } was updated to { $version }
# toast, a warning
ui-app-update-volastra-was-not-updated = { -app } was not updated
# under it. $new and $old are versions
ui-app-update-the-new-version-did-not-open = { -app } { $new } did not open, so { $old } was put back
# under it. $old is the version still there
ui-app-update-the-new-version-could-not-be-installed = The new version could not be installed. You still have { $old }.
# the same toast's button, the app menu's row and Settings' button
ui-app-update-check-for-updates = Check for Updates…
# the dialog, where looking for an update or downloading it failed
ui-app-update-check-your-internet-connection = Check your internet connection, then try again
# the same
ui-app-update-the-download-stopped = The download was interrupted. Retry continues from where it stopped.
# the same
ui-app-update-the-download-is-damaged = The downloaded file is damaged. Retry downloads it again.
# the same
ui-app-update-not-enough-space = There is not enough space on the disk. Free some space, then try again.
# the same: releases are published in a way this version cannot read
ui-app-update-this-version-is-too-old = This version is too old to update itself. Download the newest version and install it.
# the same, for anything else; the log has the reason
ui-app-update-try-again-later = Try again later. The log has the details.
# Restart to Update refused
ui-app-update-no-update-is-ready = There is no update to install
# Check for Updates refused: the app was built by the person who runs it
ui-app-update-only-an-installed-copy = This copy of { -app } was built from source, so it does not check for updates
