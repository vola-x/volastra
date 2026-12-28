### Text of crates/cad-ui/src/pdm_servers_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in row
ui-pdm-servers-views-volastra-uses-this-one-kept = { -app } uses this one, so it is left running
# in row, passed to else
ui-pdm-servers-views-stop-the-others-stopping-does = Stop the Others: { $stopping_does }
# in row, passed to child
ui-pdm-servers-views-in-use = In Use
# in row, passed to btn
ui-pdm-servers-views-use-this-one = Use This One
# in row, passed to child
ui-pdm-servers-views-stopping = Stopping…
# in row
ui-pdm-servers-views-quit-that-volastra = Quit That { -app }
# in row, passed to else
ui-pdm-servers-views-stop = Stop
# in section, passed to child
ui-pdm-servers-views-servers-on-this-computer = Servers on This Computer
# in section, passed to looking
ui-pdm-servers-views-looking = Looking…
# in section, passed to else
ui-pdm-servers-views-look-again = Look Again
# in warning, passed to in_use
ui-pdm-servers-views-n-imbrex-servers-are-running-on = { $n } { -pdm } servers are running on this computer, and { -app } uses the one at { $listen }. Stop the others so that { -app } cannot connect to the wrong one.
# in warning, passed to in_use
ui-pdm-servers-views-n-imbrex-servers-are-running-on-2 = { $n } { -pdm } servers are running on this computer, but { -app } uses a different one ({ $server }). Choose the one to keep with Use This One, then stop the others.
# in warning, passed to btn
ui-pdm-servers-views-stop-the-others = Stop the Others…
# in dialog
ui-pdm-servers-views-imbrex-servers-on-this-computer = { -pdm } Servers on This Computer
# in dialog
ui-pdm-servers-views-looking-for-the-imbrex-servers-running = Looking for { -pdm } servers on this computer…
# in dialog, passed to in_use
ui-pdm-servers-views-one-imbrex-server-runs-here-at = One { -pdm } server is running on this computer, at { $listen }. It is the one { -app } uses.
# in dialog
ui-pdm-servers-views-one-imbrex-server-runs-here-and = One { -pdm } server is running on this computer, but { -app } uses a different one. To switch, choose Use This One in Settings › { -pdm }.
# in dialog
ui-pdm-servers-views-no-imbrex-server-runs-on-this = There are no { -pdm } servers running on this computer.
# in dialog
ui-pdm-servers-views-stop-the-other-is-some-imbrex = Stop the other { $is_some } { -pdm } servers?
# in dialog, passed to in_use
ui-pdm-servers-views-volastra-uses-the-one-at-listen = { -app } uses the one at { $listen }. Each of the others has its own database, and { -app } could connect to one of them by mistake. Stopping them does not delete their databases, and you can start them again.
# in dialog, passed to in_use
ui-pdm-servers-views-n-imbrex-servers-are-running-on-3 = { $n } { -pdm } servers are running on this computer, but { -app } uses a different one ({ $server }). In Settings › { -pdm }, choose the one to keep with Use This One, then stop the others.
# in dialog
ui-pdm-servers-views-stopping-the-other-servers = Stopping the other servers…
# in dialog
ui-pdm-servers-views-count-to-stop-a-few-seconds = { $count } will be stopped. Each takes a few seconds.
# in dialog, passed to else
ui-pdm-servers-views-count-servers-are-still-running = { $count ->
    [1] A server is still running
   *[other] { $count } servers are still running
}
# in dialog, passed to map
ui-pdm-servers-views-process-pid-why = Process { $pid }: { $why }.
# in dialog, passed to ask
ui-pdm-servers-views-keep-them-running = Keep Them Running
# in dialog, passed to ask
ui-pdm-servers-views-close = Close
# in dialog, passed to go
ui-pdm-servers-views-stop-the-others-2 = Stop the Others
# in dialog, passed to go
ui-pdm-servers-views-try-again = Try Again
