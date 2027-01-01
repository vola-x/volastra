# Hosting Imbrex

An install is a Linux machine with Docker running three
services, which `compose.yaml` holds:

- **Caddy**, the only one listening outside, on 80 and 443. It gets the
  address's certificate and renews it.
- **The server**, `ghcr.io/vola-x/imbrex-server`, or an image
  `make server-image` builds.
- **Postgres 17**, on the compose's own network alone.
- **Garage** (`dxflrs/garage`, pinned), with `--local-store`: the files
  on the machine's own disk, for one Droplet.

The files are in a private S3 bucket whose key only the server holds: in
Garage beside the server, or elsewhere (Spaces) for room to grow.
Computers fetch from it and send to it by the URLs the server signs, so
no one types a folder.

Both files come from the image itself: `imbrex-server compose` prints
`compose.yaml`, and `imbrex-server init` prints its `.env` with a database
password and a setup secret made for the install. An image always prints
the compose it was made for.

## On this computer first

```sh
make server-dev                  # build the image, write the files, start
make server-dev DEV=setup        # the organisation and its first admin, once
make server-dev DEV=logs         # what the server says
make server-dev DEV=down         # stop, keeping its data; DEV=reset deletes it
make server-dev IMAGE=imbrex-server:<tag>   # an image built already
```

`scripts/server-dev.sh` runs the same `compose.yaml` and `.env` the image
prints for one Droplet (`--local-store`, below), in `target/server-dev`,
with an override (`compose.dev.yaml`) that keeps Caddy on the loopback on
ports of its own and names the project `imbrex-dev`, so its containers and
volumes never meet another install's, this computer's own Imbrex service
among them. An install made before Garage came in is reset first
(`DEV=reset`): its `.env` named another S3 server.

In Volastra: Settings › Imbrex, server `http://localhost:8091`, then Sign
In. Computers reach the store at `http://localhost:8091/s3`, through Caddy
as on a Droplet. With `IMBREX_ADDRESS=https://localhost:8491` in
`target/server-dev/.env`, Caddy serves TLS from its own authority, which
Volastra does not trust: try it with `curl -k`, or with the authority's
root from `/data/caddy/pki/authorities/local/root.crt` in the Caddy
container.

The image's build fetches nothing but its base image, `rust:1.97-alpine`
(the server runs on an empty one): its crates are copied from this
computer's cargo cache (`cargo vendor --offline`).

## On DigitalOcean, by hand

It costs about $17 a month for a small
team. Make everything in one region, the one nearest the team.

1. **The bucket.** Spaces Object Storage › Create a Bucket, file listing
   restricted (private).
2. **Its key.** Spaces Object Storage › Access Keys › Create Access Key:
   limited to that bucket, read, write and delete. Copy the key and its
   secret, which are shown once.
3. **The machine.** Create a Droplet from the Marketplace's Docker image
   (Ubuntu with Docker Engine and Compose), 2 GB, with your SSH key.
   Attach a reserved IP to it, and a firewall that lets in 80 and 443
   (TCP), 443 (UDP), and 22 from your own address only.
4. **The address.** At your domain's DNS, an A record pointing a name
   (`imbrex.example.com`) at the reserved IP.
5. **The install**, on the Droplet:

   ```sh
   mkdir imbrex && cd imbrex
   image=ghcr.io/vola-x/imbrex-server:<version>
   docker run --rm "$image" updater > update.sh
   sudo bash update.sh install
   docker run --rm "$image" compose --updater > compose.yaml
   [ -e .env ] || docker run --rm "$image" init --address imbrex.example.com > .env
   for p in 80/tcp 443/tcp 443/udp; do ufw route allow proto ${p#*/} from any to any port ${p%/*}; done
   nano .env                   # the bucket: endpoint, region, name, key, secret
   docker compose up -d
   docker compose exec server imbrex-server setup
   ```

   Volastra shows the version it works with in **Set Up on a Linux Server**.
   The Marketplace's image has a firewall of its own, `ufw`, which keeps the web's
   ports closed until the `ufw` line opens them.

   `[ -e .env ] ||` keeps an install's `.env` from ever being written over:
   its database password is read only as the database is first made. On
   Spaces, the endpoint is `https://<region>.digitaloceanspaces.com` and the
   region its code (`fra1`). `setup` asks for the organisation, your name
   and email, and a password (not shown as it is typed), and makes the
   organisation with you as its admin.
6. **In the app**: Settings › the PDM, the server
   `https://imbrex.example.com`, Check, then Sign In. Settings shows no
   store folder: the store is the server's.

`docker compose logs -f server` shows what the server says.

## One Droplet, the files on its disk

```sh
imbrex-server compose --local-store > compose.yaml
imbrex-server init --local-store --address <domain> > .env
```

With the updater, `update.sh install --local-store` and `compose --local-store --updater`.

Garage, an S3 server, runs beside the server and keeps the files in its
own volumes on the Droplet's disk; nothing in `.env` is to fill in but the
address. `init` makes the store's key (`IMBREX_S3_KEY_ID`, `_S3_SECRET`),
Garage's RPC secret and its admin token. As it starts, the server makes
Garage ready through its admin API (`imbrex/server/src/garage.rs`): the
machine's place in its layout, the key imported, the bucket `store` made,
the key allowed to read and write it, each only when not done already.

Computers reach it at the address's `/s3`: Caddy strips the prefix and
passes the request on, Host and all, so the URL the server signed holds
(`IMBREX_S3_PUBLIC_ENDPOINT` is `<address>/s3`; a public endpoint's path is
in the URL and never in the signature, `s3::Endpoint::prefix`). One DNS
record and one certificate serve both. The Droplet's disk is the limit
(25 GB on the $6 one); a volume or Spaces is the way to more. Both flags
go together: `--local-store --managed-database`.

## A managed database

```sh
imbrex-server compose --managed-database > compose.yaml   # no Postgres of its own
imbrex-server init --managed-database --address <domain> > .env
```

With the updater, both take `--managed-database` too.

`.env` then asks for `IMBREX_DATABASE_URL`: the managed database's
connection string as its provider shows it, with `?sslmode=require`
(DigitalOcean's has it). The server reaches it over TLS (sqlx with
rustls); `require` encrypts without checking the certificate, as
DigitalOcean's own string does. Backups and upgrades are then the
provider's.

## Updating

With the updater, an admin updates the server from Volastra: Settings › Imbrex ›
**Update Server…**. A server Volastra set up in the cloud has it. `update.sh` is the image's
own (`imbrex-server updater`), and runs on the machine, not in a container:

1. Volastra asks the server, which leaves the version in `update/asked`. systemd
   (`imbrex-update.path`) starts the updater, which takes a version's name and nothing else.
2. It downloads the new image while the old one runs, stops the server, and copies the
   database into `backups/`, where the last three stay.
3. It writes the new version's `compose.yaml`, sets `IMBREX_IMAGE`, and waits for the server
   to answer.
4. If it does not, the earlier `compose.yaml`, image and database are put back. An update the
   machine was restarted in the middle of is finished or undone as it starts.

Caddy serves how it goes (`/v1/updating`) while the server is away, so Volastra can tell
everyone. The log is `/var/log/imbrex-update.log`. Changes of your own to `compose.yaml` are
replaced by an update: put them in `compose.override.yaml`.

To add the updater to an install that has none, in its folder, with the same flags the
install has (`--local-store`, `--managed-database`):

```sh
image=ghcr.io/vola-x/imbrex-server:<new version>
docker run --rm "$image" updater > update.sh
sudo bash update.sh install <flags>
docker run --rm "$image" compose <flags> --updater > compose.yaml
# IMBREX_IMAGE in .env to the new version, then
docker compose up -d
```

By hand, without it:

```sh
image=ghcr.io/vola-x/imbrex-server:<new version>
docker run --rm "$image" compose > compose.yaml
# IMBREX_IMAGE in .env to the new version, then
docker compose pull && docker compose up -d
```

The server migrates its database as it starts, and refuses one that a
newer server migrated, so there is no going back without a dump made
before. Caddy and Postgres follow their major versions (`caddy:2`,
`postgres:17-alpine`) on every `pull`. A Postgres major upgrade (17 to 18)
is a dump and a restore, never a changed tag.

## Backups

The updater copies the database before each update, into `backups/` on the machine. Regular
backups are not built yet. By hand:

```sh
docker compose exec -T postgres pg_dump -U imbrex imbrex | gzip > imbrex-$(date +%F).sql.gz
```

A restore is a new install, its database filled from the dump before the
server first starts (`docker compose up -d postgres`, then
`gunzip -c dump.sql.gz | docker compose exec -T postgres psql -U imbrex imbrex`,
then `docker compose up -d`). With the files in Spaces, they are in the
bucket all along. With them on the Droplet's own disk (`--local-store`),
the files and the database are on the one machine and go together: a
lost Droplet loses both, until backups are built, so take DigitalOcean's
Droplet backups (a weekly copy of the whole disk, at a fifth of its price
as DigitalOcean listed it, not checked here) or copy Garage's volumes off
it as well. That is the cost of the $6 install.

## Building the image

```sh
make server-image                          # this Mac's architecture, into Docker here
make server-image PLATFORMS=linux/amd64    # a Droplet's: emulated on Apple silicon, slow
make server-image PLATFORMS=linux/amd64,linux/arm64 PUSH=1   # both, published
```

To publish, sign in first (`docker login ghcr.io`), and make a builder that takes
two platforms once: `docker buildx create --use`.

`scripts/server-image.sh` builds from a workspace of the four crates the
server needs (`target/server-image`, `CONTEXT=1` to make it alone), so
nothing of the app is fetched. The binary is static (musl) and stripped,
on an empty base, and runs as an unprivileged user. `PUSH=1` publishes the
version in `imbrex/server/Cargo.toml` under the name Volastra fetches. A new
package on GHCR is private until it is made public in its settings.

## A server you have changed

Imbrex is under the AGPL 3, so whoever runs a changed server offers its source
to the people who use it. Set `IMBREX_SOURCE` in `.env` to the address your
source is at. The page an invitation opens links to it.

## Not ready yet

- An install without a domain name.
- Regular backups that run by themselves.
- Files on a Droplet's own disk have been tried on one computer only
  (`make server-dev`), not on a Droplet or on amd64.
