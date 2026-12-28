### Text of crates/cad-ui/src/pdm_servers.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in org, passed to org
ui-pdm-servers-a-server-of-several-organisations = A server with several organisations
# in org, passed to org
ui-pdm-servers-not-set-up-yet = Not set up yet
# in how, passed to gone
ui-pdm-servers-since-deleted = , since deleted
# in how
ui-pdm-servers-from-home-relative-gone = {" "}from { $home_relative }{ $gone }
# in how, passed to runs
ui-pdm-servers-a-server-program-process-pid-program = a server program (process { $pid }){ $program }
# in how, passed to runs
ui-pdm-servers-inside-a-volastra-run-by-a = inside a { -app } run by a script or test (process { $pid })
# in how
ui-pdm-servers-inside-this-volastra = inside this { -app }
# in how, passed to runs
ui-pdm-servers-home-relative-process-pid = { $home_relative } (process { $pid })
# in how, passed to map_or
ui-pdm-servers-another-program = another program
# in facts
ui-pdm-servers-api-protocol = API { $protocol }
# in facts, passed to else
ui-pdm-servers-api-protocol-not-this-volastras-protocol2 = API { $protocol }, but this { -app } needs { $protocol2 }
# in facts, passed to push
ui-pdm-servers-built-now-ms = built { $now } { $ms }
# in facts, passed to push
ui-pdm-servers-an-older-build = an older build
# in stopping_does, passed to runs
ui-pdm-servers-stopped-its-database-with-it = stops, and so does its database
# in stopping_does
ui-pdm-servers-quits-that-volastra = quits that { -app }
# in stopping_does
ui-pdm-servers-not-volastras-stop-it-where-it = not started by { -app }. Stop it where it was started.
# in stop, passed to Err
ui-pdm-servers-it-would-not-stop = The server could not be stopped
# in stop
ui-pdm-servers-that-volastra-is-still-open-it = That { -app } is still open. It may be asking whether to save changes.
# in stop
ui-pdm-servers-it-is-not-volastras-stop-it = This was not started by { -app }. Stop it where it was started.
# in stop, passed to Err
ui-pdm-servers-stopping-servers-is-built-for-macos = Stopping servers only works on macOS and Linux so far
# in pdm_servers_same_version, passed to say_status
ui-pdm-servers-the-imbrex-server-at-from-uses = The { -pdm } server at { $from } uses a different API version. Using { $name }'s server at { $to }, which matches this { -app }.
# in pdm_servers_run, passed to ok_or
ui-pdm-servers-pdm-servers-use-which-server-listen = pdm.servers use needs the server's address (listen)
# in pdm_servers_run, passed to Err
ui-pdm-servers-no-imbrex-server-runs-at-listen = There is no { -pdm } server running at { $listen }
# in pdm_servers_run, passed to ok_or
ui-pdm-servers-pdm-servers-stop-which-server-pid = pdm.servers stop needs the server's process number (pid)
# in pdm_servers_run, passed to ok_or
ui-pdm-servers-that-server-is-not-running-now = That server is no longer running
# in pdm_servers_run, passed to Err
ui-pdm-servers-no-server-here-answers-at-typed = { -app } uses { $typed }, but the server there is not responding. Choose the one to keep with Use This One, then stop the others.
# in pdm_servers_run, passed to Err
ui-pdm-servers-pdm-servers-no-other = pdm.servers: there is no { $other }
# in pdm_servers_stop, passed to Err
ui-pdm-servers-a-script-only-looks-at-the = Scripts can only list the servers on this computer. They cannot stop them.
# in pdm_servers_stop, passed to Err
ui-pdm-servers-the-server-at-listen-is-not = The server at { $listen } was not started by { -app }. Stop it where it was started.
# in pdm_servers_stopped, passed to else
ui-pdm-servers-stopped-imbrex-servers-on-this-computer = { $stopped ->
    [1] An { -pdm } server on this computer was stopped
   *[other] { $stopped } { -pdm } servers on this computer were stopped
}
# in pdm_servers_stopped, passed to pdm_say_failed
ui-pdm-servers-the-imbrex-server-was-not-stopped = The { -pdm } server was not stopped: { $why }
# in harness_servers, passed to ok_or
ui-pdm-servers-debug-pdm-servers-servers = debug.pdm_servers: servers
# What stopping a server this app runs does, as the question says it
ui-pdm-servers-stopped = stopped
