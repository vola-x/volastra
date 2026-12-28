### Text of crates/cad-ui/src/terminals.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in mark
ui-terminals-is-running = is running
# in mark
ui-terminals-is-open = is open
# in mark
ui-terminals-is-working = is working
# in mark
ui-terminals-needs-an-answer = needs an answer
# in mark
ui-terminals-has-finished = has finished
# in mark
ui-terminals-stopped-on-an-error = stopped on an error
# in mark
ui-terminals-has-finished-or-needs-an-answer = has finished or needs an answer
# in running_said, passed to Some
ui-terminals-said-is-running = { $said } is running
# in running_said, passed to Some
ui-terminals-said-are-running = { $said } are running
# in terminal_mark
ui-terminals-join-in-the-terminal = { $join } in the terminal
# in terminal_folder
ui-terminals-untitled = Untitled
# in command_line
ui-terminals-bin-sh-exec-to-string-lossy = #!/bin/sh{"\u000A"}exec { $to_string_lossy } { $cli } "$@"{"\u000A"}
# in open_terminal_in, passed to Err
ui-terminals-terminals-are-not-built-for-this = The Terminal does not work on this system yet
# in open_terminal_in, passed to ok_or
ui-terminals-open-a-part-an-assembly-or = Open a part, an assembly or a drawing first
# in open_terminal_in, passed to map_err
ui-terminals-the-command-line-could-not-be = The command line could not be installed: { $e }
# in open_terminal_in, passed to Err
ui-terminals-turn-on-settings-general-scripting-first = Turn on Settings › General › Scripting first. { $name } needs it to work with { -app }.
# in open_terminal_in, passed to map_err
ui-terminals-the-skill-could-not-be-written = The skill could not be saved: { $e }
# in open_terminal_in, passed to map_err
ui-terminals-the-terminal-could-not-start-e = The terminal could not be started: { $e }
# in terminal_document, passed to ok_or_else
ui-terminals-no-part-or-assembly-shows-name = There is no open part or assembly. Name one, or open one.
# in terminal_document
ui-terminals-the-document-this-terminal-is-of = This terminal's document is no longer open. Name another one with --doc (doc.list).
# in agents_wait, passed to then
ui-terminals-turn-on-settings-general-scripting-first-2 = Turn on Settings › General › Scripting first
# in open_agent, passed to ok_or_else
ui-terminals-there-is-no-agent-called-id = There is no agent called { $id }
# in open_agent
ui-terminals-no-agent-was-found-on-this = No agents were found on this computer. Install { $or }.
# in open_agent, passed to Err
ui-terminals-name-was-not-found-on-this = { $name } was not found on this computer. Install it first.
# in terminal_command, passed to ok_or_else
ui-terminals-no-terminal-is-open = No terminal is open
# in terminal_command, passed to Err
ui-terminals-select-some-text-first = Select some text first
