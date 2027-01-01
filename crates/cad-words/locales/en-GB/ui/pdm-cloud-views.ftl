### Text of crates/cad-ui/src/pdm_cloud_views.rs, moved unchanged. Each message's
### comment names the function it is in and what it is passed to.

# in steps
ui-pdm-cloud-views-server = Server
# in steps
ui-pdm-cloud-views-token = Token
# in steps
ui-pdm-cloud-views-you = You
# in steps
ui-pdm-cloud-views-build = Build
# in token_page, passed to token_step
ui-pdm-cloud-views-open-digitalocean = Open DigitalOcean
# in token_page, passed to hint
ui-pdm-cloud-views-sign-in-or-make-an-account = Sign in or create an account.
# in token_page, passed to token_step
ui-pdm-cloud-views-make-a-token = Make a token
# in token_page, passed to hint
ui-pdm-cloud-views-api-generate-new-token-with-these = Go to API › Generate New Token and choose Custom Scopes. The token needs these scopes:
# in your_turn, passed to copied
ui-pdm-cloud-views-copied = Copied
# in token_page, passed to token_step
ui-pdm-cloud-views-paste-it-here = Paste it here
# in token_page, passed to input
ui-pdm-cloud-views-dop-v1 = dop_v1_…
# in server_page, passed to billed
ui-pdm-cloud-views-setup-was-not-finished-build-it = Setup was not finished. Build It continues with what is already in your DigitalOcean account.
# in token_page, passed to link
ui-pdm-cloud-views-forget-it = Forget It
# in where_page, passed to child
ui-pdm-cloud-views-nearest = Nearest
# in steps
ui-pdm-cloud-views-address = Address
# in where_page, passed to label
ui-pdm-cloud-views-dns-record = DNS record
# in where_page, a choice under DNS record
ui-pdm-cloud-views-add-it-for-me = Add it for me
# in where_page, a choice under DNS record
ui-pdm-cloud-views-ill-add-it-myself = I'll add it myself
# in cost and server_page
ui-pdm-cloud-views-c0-a-month = ${ $c0 } a month
# in you_page, passed to hint
ui-pdm-cloud-views-youll-be-the-first-admin-invite = You will be the first admin. Invite everyone else when it is running.
# in you_page, passed to field
ui-pdm-cloud-views-organisation = Organisation
# in you_page, passed to field
ui-pdm-cloud-views-your-organisation = Your organisation
# in you_page, passed to field
ui-pdm-cloud-views-your-name = Your name
# in you_page, passed to field
ui-pdm-cloud-views-email = Email
# in you_page, passed to field
ui-pdm-cloud-views-password = Password
# in you_page, passed to field
ui-pdm-cloud-views-at-least-8-characters = At least 8 characters
# in you_page, passed to field
ui-pdm-cloud-views-confirm-password = Confirm password
# in you_page, passed to field
ui-pdm-cloud-views-again = Again
# in you_page, passed to field
ui-pdm-cloud-views-first-project = First project
# in you_page, passed to field, and in part_card
ui-pdm-cloud-views-optional = Optional
# in you_page, passed to hint
ui-pdm-cloud-views-your-password-is-sent-only-to = Your password is sent only to your new server.
# in your_turn, passed to child
ui-pdm-cloud-views-your-turn = Your turn
# in your_turn, passed to child
ui-pdm-cloud-views-add-this-dns-record = Add this DNS record
# in your_turn, passed to child
ui-pdm-cloud-views-replace-the-dns-record = Replace the DNS record
# in your_turn, passed to hint
ui-pdm-cloud-views-domain-already-has-a-dns-record = { $domain } already has a DNS record that points somewhere else. To use this name for { -pdm }, replace that record with this one.
# in your_turn, passed to hint
ui-pdm-cloud-views-add-it-where-you-manage-your = Add it where you manage your domain.
# in your_turn, passed to col
ui-pdm-cloud-views-type = Type
# in your_turn, passed to col
ui-pdm-cloud-views-name = Name
# in your_turn, passed to col
ui-pdm-cloud-views-value = Value
# in your_turn, passed to else
ui-pdm-cloud-views-copy = Copy
# in your_turn, passed to hint
ui-pdm-cloud-views-waiting-for-the-record = Waiting for the record…
# in step_row
ui-pdm-cloud-views-waiting-for-you = waiting for you
# in done, passed to done_card
ui-pdm-cloud-views-org-in-the-cloud = { $org } · in the cloud
# in done_card
ui-pdm-cloud-views-imbrex-is-running = { -pdm } is running.
# in done_card
ui-pdm-cloud-views-open-imbrex = Open { -pdm }
# in done_card, passed to dialog_button
ui-pdm-cloud-views-invite-your-team = Invite Your Team…
# in dialog, passed to btn_off
ui-pdm-cloud-views-next = Next
# in dialog, passed to link
ui-pdm-cloud-views-use-another-provider-or-server-instead = Use a different provider or server
# in dialog, passed to Some
ui-pdm-cloud-views-runs-in-your-digitalocean-account = Runs in your DigitalOcean account.
# in dialog, passed to b
ui-pdm-cloud-views-back = Back
# in dialog, passed to btn_off
ui-pdm-cloud-views-build-it = Build It
# in dialog, passed to b
ui-pdm-cloud-views-retry = Retry
# in dialog, passed to b
ui-pdm-cloud-views-close = Close
# in dialog, passed to child
ui-pdm-cloud-views-billing-has-started-c0-a-month = Billing has started at about ${ $c0 } a month. You can close this window.
# in dialog, passed to Some
ui-pdm-cloud-views-two-to-three-minutes = Two to three minutes.
# in dialog, in place of Two to three minutes where a managed database is made
ui-pdm-cloud-views-eight-minutes-or-more = Eight minutes or more.
# in dialog, passed to Guided
ui-pdm-cloud-views-set-up-in-the-cloud = Set Up in the Cloud
# in part_row, under Create the server
ui-pdm-cloud-views-part-creating = Creating
# in part_row, under Create the server
ui-pdm-cloud-views-part-starting = Starting
# in part_row, under Create the server
ui-pdm-cloud-views-part-attaching-its-address = Attaching its address
# in part_row, under Create the server
ui-pdm-cloud-views-part-setting-the-firewall-rules = Setting the firewall rules
# in part_row, under Install Imbrex
ui-pdm-cloud-views-part-waiting-for-it-to-start-up = Waiting for the server to start up
# in part_row, under Install Imbrex
ui-pdm-cloud-views-part-downloading = Downloading
# in part_row, under Install Imbrex: how many of its programs are in
ui-pdm-cloud-views-part-downloading-done-of = Downloading, { $done } of { $of }
# in part_row, under Install Imbrex
ui-pdm-cloud-views-part-starting-the-database = Starting the database
# in part_row, under Install Imbrex
ui-pdm-cloud-views-part-starting-imbrex = Starting { -pdm }
# in server_page, passed to question
ui-pdm-cloud-views-what-should-your-server-have = What should your server have?
# in server_page, passed to question
ui-pdm-cloud-views-the-server-alone-is-enough = The server alone is enough for a small team.
# in server_page, a card's name
ui-pdm-cloud-views-imbrex-server = { -pdm } server
# in server_page, under the card { -pdm } server
ui-pdm-cloud-views-runs-imbrex-for-your-whole-team = Runs { -pdm } for your whole team. Your files and database are kept on its 25 GB disk, unless you add the options beside it.
# in server_page, a card's name
ui-pdm-cloud-views-managed-database = Managed database
# in server_page, under the card Managed database
ui-pdm-cloud-views-keeps-the-database-on-its-own-server = Keeps the database on a server of its own. DigitalOcean backs it up every day.
# in server_page, a card's name
ui-pdm-cloud-views-spaces-storage = Spaces storage
# in server_page, under the card Spaces storage
ui-pdm-cloud-views-keeps-your-files-apart-from-the-server = Keeps your files apart from the server, with room for 250 GB. They are safe if the server is lost.
# in part_card, under the card's name
ui-pdm-cloud-views-required = Required
# in server_page, what an option adds to the price
ui-pdm-cloud-views-plus-usd-a-month = + ${ $usd } a month
# in cost, after the price a month
ui-pdm-cloud-views-billed-by-digitalocean = billed by DigitalOcean
# in cost, under the price a month
ui-pdm-cloud-views-prices-are-approximate = Prices are approximate. Check DigitalOcean for the total cost.
# in where_page, passed to question
ui-pdm-cloud-views-where-should-the-server-run = Where should the server run?
# in where_page, passed to question
ui-pdm-cloud-views-choose-the-region-nearest-your-team = Choose the region nearest your team.
# in where_page, passed to question
ui-pdm-cloud-views-what-address-should-the-server-have = What address should the server have?
# in where_page, passed to question
ui-pdm-cloud-views-a-domain-or-subdomain-that-you-own = A domain or subdomain that you own.
# in where_page, under Add it for me
ui-pdm-cloud-views-for-a-domain-managed-in-digitalocean = For a domain whose DNS is managed in DigitalOcean.
# in where_page, under I'll add it myself
ui-pdm-cloud-views-for-any-other-domain = For any other domain. You will be shown the record.
# in scope_for, what the token's droplet scopes are for
ui-pdm-cloud-views-for-the-server = for the server
# in scope_for, what the token's reserved_ip scopes are for
ui-pdm-cloud-views-for-its-address = for its address
# in scope_for, what the token's firewall scopes are for
ui-pdm-cloud-views-for-its-firewall = for its firewall
# in scope_for, what the token's database scopes are for
ui-pdm-cloud-views-for-the-database = for the database
# in scope_for, what the token's spaces_key scopes are for
ui-pdm-cloud-views-for-the-files = for the files
# in scope_for, what the token's domain scopes are for
ui-pdm-cloud-views-for-the-dns-record = for the DNS record
# in token_says, under the field once DigitalOcean has been asked
ui-pdm-cloud-views-the-token-has-everything = The token has every scope it needs
# in token_says, passed to link
ui-pdm-cloud-views-try-again = Try Again
# in takes, beside Create the server
ui-pdm-cloud-views-takes-about-a-minute = takes about a minute
# in takes, beside Install Imbrex
ui-pdm-cloud-views-takes-one-to-two-minutes = takes 1 to 2 minutes
# in takes, beside Create the managed database
ui-pdm-cloud-views-takes-five-minutes-or-more = takes 5 minutes or more
# in server_page, passed to billed: one deleted in part, or disconnected from
ui-pdm-cloud-views-what-was-set-up-for-org-is-still = Everything set up for { $org } is still in your DigitalOcean account, and is billed.
# in billed, a button that asks for a token first
ui-pdm-cloud-views-delete-everything-asks = Delete Everything…
# in dialog, a button on a build that failed, which deletes at once
ui-pdm-cloud-views-cancel-and-delete = Cancel and Delete
# in dialog, the same where a token is asked for first
ui-pdm-cloud-views-cancel-and-delete-asks = Cancel and Delete…
# in build_page, under a build that failed
ui-pdm-cloud-views-what-was-created-is-still-in-your = Everything created so far is still in your DigitalOcean account, and is billed until you delete it.
# in delete_later, a switch over the token's steps
ui-pdm-cloud-views-let-the-app-delete-the-server-later = Let { -app } delete the server later
# in delete_later, under the switch's name
ui-pdm-cloud-views-adds-the-delete-scopes = Adds the delete scopes, and saves the token in the keychain.
