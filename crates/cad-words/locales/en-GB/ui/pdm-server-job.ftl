### Text of crates/cad-ui/src/pdm_server_job.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in title, passed to self
ui-pdm-server-job-update-server = Update Server
# in title
ui-pdm-server-job-start-imbrex = Start { -pdm }
# in done
ui-pdm-server-job-the-local-imbrex-server-is-updated = The local { -pdm } server was updated.
# in done
ui-pdm-server-job-the-local-imbrex-server-is-running = The local { -pdm } server is running.
# in failed
ui-pdm-server-job-the-local-imbrex-server-was-not = The local { -pdm } server was not updated.
# in failed
ui-pdm-server-job-the-local-imbrex-server-did-not = The local { -pdm } server could not be started.
# in new
ui-pdm-server-job-download-the-new-server = Download the new server
# in new
ui-pdm-server-job-back-up-the-database = Back up the database
# in new
ui-pdm-server-job-start-the-new-server = Start the new server
# in new
ui-pdm-server-job-connect-to-the-server = Connect to the server
# in new
ui-pdm-server-job-start-the-server = Start the server
# in blocking, passed to Err
ui-pdm-server-job-it-stopped-unexpectedly = The work on the server stopped unexpectedly.
# in image_for
ui-pdm-server-job-build-the-imbrex-servers-image-first = Build the { -pdm } server's image first (scripts/server-image.sh).
# in image_for, passed to Err
ui-pdm-server-job-build-a-newer-imbrex-server-image = Build a newer { -pdm } server image first (scripts/server-image.sh). The newest on this computer is already running.
# in run, passed to Err
ui-pdm-server-job-the-server-started-but-it-is = The server started, but it still uses API { $protocol }. { -app } needs API { $protocol2 }.
# in answers, passed to Err
ui-pdm-server-job-the-server-did-not-answer-at = The server at { $authority } did not respond within { $as_secs } s.
# in pdm_job_ran
ui-pdm-server-job-show-progress = Show Progress
# in pdm_job_tick, passed to unwrap_or_else
ui-pdm-server-job-the-server-speaks-another-version = The server is a different version.
# in pdm_job_tick, passed to link
ui-pdm-server-job-this-computer-was-signed-out-of = This computer was signed out of { -pdm }. Sign in again.
# in pdm_job_tick, passed to link
ui-pdm-server-job-this-computer-did-not-connect-within = This computer could not connect within { $as_secs } s.
# in pdm_job_command, passed to Err
ui-pdm-server-job-there-is-no-progress-to-show = There is no progress to show.
# in pdm_job_command
ui-pdm-server-job-no-local-imbrex-server-is-set = No local { -pdm } server is set up on this computer.
# in pdm_job_command
ui-pdm-server-job-only-an-admin-can-update-the = Only an admin can update the { -pdm } server.
# in pdm_job_command, passed to Err
ui-pdm-server-job-pdm-server-job-nothing-to-other = pdm.server_job: there is no { $other }
# in pdm_job_recorded, passed to Some
ui-pdm-server-job-start-rancher-desktop = Start Rancher Desktop
# in pdm_job_recorded_tick, passed to Err
ui-pdm-server-job-the-server-did-not-answer-at-2 = The server at localhost:7380 did not respond within 90 s (recorded).
# in done
ui-pdm-server-job-the-imbrex-server-was-updated = The { -pdm } server was updated
# in failed
ui-pdm-server-job-the-imbrex-server-was-not-updated = The { -pdm } server was not updated
# in pdm_job_follow: a step's title, once the new version did not start
ui-pdm-server-job-put-the-earlier-version-back = Put the earlier version back
# in pdm_job_follow: why the update failed
ui-pdm-server-job-the-new-version-could-not-be = The new version could not be downloaded. The server was not changed.
# in pdm_job_follow: why the update failed
ui-pdm-server-job-the-database-could-not-be-copied = The database could not be backed up. The server was not changed.
# in pdm_job_follow: why the update failed
ui-pdm-server-job-the-new-version-did-not-start = The new version did not start. The earlier version is running again, with everything as it was.
# in pdm_job_follow: why the update failed, and the server is down
ui-pdm-server-job-the-earlier-version-could-not-be = The server is not running, because the earlier version could not be started again. The log on the server is /var/log/{ $id }-update.log
