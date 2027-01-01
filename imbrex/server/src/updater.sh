#!/bin/bash
# @PDM@'s updater: moves this install to another version when an Admin asks
# for it in @APP@. `@PROGRAM@ updater` prints it; it is kept beside compose.yaml.
#
#   bash update.sh install [--local-store] [--managed-database]   as root: puts it in place
#   bash update.sh run                                            does what was asked, if anything
#
# The server's container can only leave a version's name in update/asked, which
# is checked here. What people read while the server is away is in update/said,
# which only this writes.
set -euo pipefail
umask 077
cd "$(dirname "$(readlink -f "$0")")"
id=@ID@
var=@VAR@
# the user the server's image runs as
server_user=65532
log=/var/log/$id-update.log

install() {
  local a flags=()
  for a in "$@"; do
    case $a in
      --local-store | --managed-database) flags+=("$a") ;;
      *) echo "unknown argument $a. install accepts --local-store and --managed-database." >&2; exit 1 ;;
    esac
  done
  [ "$(id -u)" = 0 ] || { echo "Run this as root: sudo bash update.sh install" >&2; exit 1; }
  mkdir -p update/asked update/said backups
  chmod 755 update update/said
  chmod 700 update/asked backups
  chown "$server_user:$server_user" update/asked
  if [ $# -gt 0 ] || [ ! -e update/flags ]; then
    echo "${flags[*]-}" > update/flags
  fi
  if ! command -v systemctl >/dev/null; then
    echo "The updater needs systemd. Without it, @PDM@ is updated by hand." >&2
    return 0
  fi
  cat > "/etc/systemd/system/$id-update.service" <<EOF
[Unit]
Description=Update @PDM@ when an Admin asks for it
After=docker.service network-online.target
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=/bin/bash "$PWD/update.sh" run

[Install]
WantedBy=multi-user.target
EOF
  cat > "/etc/systemd/system/$id-update.path" <<EOF
[Unit]
Description=Wait for an Admin to ask for an update of @PDM@

[Path]
PathExists=$PWD/update/asked/request

[Install]
WantedBy=multi-user.target
EOF
  chmod 644 "/etc/systemd/system/$id-update.service" "/etc/systemd/system/$id-update.path"
  systemctl daemon-reload
  # the service at every start too: an update the machine was restarted in the
  # middle of is finished or undone
  systemctl enable -q "$id-update.service"
  systemctl enable -q --now "$id-update.path"
  echo 1 > update/said/ready
  chmod 644 update/said/ready
}

# a setting of .env
value() { sed -n "s/^${var}_$1=//p" .env | tail -n 1; }

# what people are told, and what is being done, for a restart in the middle
say() { # <part> <running|done|failed> [whether the earlier version is running]
  part=$1
  printf '{"from":"%s","to":"%s","part":"%s","state":"%s","put_back":%s,"began":%s}\n' \
    "${from//[^A-Za-z0-9._-]/}" "$to" "$1" "$2" "${3:-false}" "$began" > update/said/next
  chmod 644 update/said/next
  mv -f update/said/next update/said/state.json
  echo "$(date -u +%FT%TZ) $from -> $to: $1 $2"
  if [ "$2" = running ]; then
    printf '%s\n' "$part" "$from" "$to" "$began" > update/doing.new
    mv -f update/doing.new update/doing
  else
    rm -f update/doing
  fi
}

# psql or pg_dump on the install's database, its own or a managed one. The
# address of a managed one holds a password: in the environment, never an
# argument
database() {
  if [ -n "$(value DATABASE_URL)" ]; then
    DB=$(value DATABASE_URL) docker run --rm -i -e DB postgres:17-alpine \
      sh -c 'c=$1; shift; exec "$c" -d "$DB" "$@"' sh "$@"
  else
    local c=$1
    shift
    docker compose exec -T postgres "$c" -U "$id" -d "$id" "$@"
  fi
}

# the server's container answers. Not while it starts, and its database is
# migrated; never once it keeps stopping
answers() {
  local until=$((SECONDS + 1800)) c n
  while [ $SECONDS -lt $until ]; do
    docker compose exec -T server /usr/local/bin/server answers > /dev/null 2>&1 && return 0
    c=$(docker compose ps -aq server | head -n 1)
    n=$(docker inspect -f '{{.RestartCount}}' "$c" 2>/dev/null || echo 0)
    [ "${n:-0}" -lt 5 ] || break
    sleep 2
  done
  docker compose logs --no-color --tail 40 server || true
  return 1
}

download() {
  # what the copy of a managed database is made with
  if [ -n "$(value DATABASE_URL)" ] && ! docker image inspect postgres:17-alpine > /dev/null 2>&1; then
    timeout 1800 docker pull -q postgres:17-alpine || return 1
  fi
  timeout 1800 docker pull -q "$next" &&
    docker run --rm "$next" compose $(cat update/flags) --updater > update/compose.new &&
    docker run --rm "$next" updater > update/update.new &&
    bash -n update/update.new &&
    env "${var}_IMAGE=$next" timeout 1800 docker compose --project-directory . \
      -f update/compose.new pull -q --policy missing
}

back_up() {
  # stopped first: nothing is committed that going back would lose
  docker compose stop server &&
    database pg_dump --no-owner --no-privileges | gzip > update/database.new &&
    mv -f update/database.new update/database.sql.gz &&
    cp -p update/database.sql.gz "backups/before-$to-$(date -u +%Y%m%d-%H%M%S).sql.gz" &&
    { ls -1t backups/before-*.sql.gz | tail -n +4 | xargs -r rm -f --; }
}

# $1 in place of $2, whoever owns that
replace() {
  chown --reference="$2" "$1" && chmod --reference="$2" "$1" && mv -f "$1" "$2"
}

# a whole copy or none: a full disk never leaves half a file under its name
copy() { cp -p "$1" "$2.copy" && mv -f "$2.copy" "$2"; }

start() {
  rm -f update/compose.old update/env.old
  copy compose.yaml update/compose.old && copy .env update/env.old &&
    { grep -v "^${var}_IMAGE=" .env; echo "${var}_IMAGE=$next"; } > update/env.new &&
    replace update/env.new .env && replace update/compose.new compose.yaml &&
    docker compose up -d && answers
}

# SQL that drops everything of the server's. Not the schema itself, nor what
# an extension made: a managed database's user may own neither
empty() {
  cat <<'EOF'
set client_min_messages = warning;
do $empty$
declare
  all_of_it text;
begin
  select string_agg(s, ' ') into all_of_it from (
    select format('drop %s if exists public.%I cascade;',
                  case c.relkind when 'v' then 'view' when 'm' then 'materialized view'
                                 when 'S' then 'sequence' when 'f' then 'foreign table'
                                 else 'table' end, c.relname) as s
      from pg_class c
     where c.relnamespace = 'public'::regnamespace
       and c.relkind in ('r', 'p', 'v', 'm', 'S', 'f')
       and not exists (select from pg_depend d where d.objid = c.oid and d.deptype = 'e')
    union all
    select format('drop routine if exists %s cascade;', p.oid::regprocedure)
      from pg_proc p
     where p.pronamespace = 'public'::regnamespace
       and not exists (select from pg_depend d where d.objid = p.oid and d.deptype = 'e')
    union all
    select format('drop type if exists public.%I cascade;', t.typname)
      from pg_type t
     where t.typnamespace = 'public'::regnamespace
       and t.typtype in ('e', 'd')
       and not exists (select from pg_depend d where d.objid = t.oid and d.deptype = 'e')
  ) dropped;
  if all_of_it is not null then
    execute all_of_it;
  end if;
end
$empty$;
EOF
}

# the earlier version and its database, as they were
put_back() {
  docker compose stop server || true
  if [ -e update/env.old ] && [ -e update/compose.old ]; then
    copy update/compose.old compose.yaml && copy update/env.old .env || return 1
  fi
  docker compose stop server || true
  # all of it or none
  { empty; gunzip -c update/database.sql.gz; } |
    database psql -q -v ON_ERROR_STOP=1 -1 -f - > /dev/null &&
    docker compose up -d && answers
}

finish() {
  say start done
  rm -f update/env.old update/compose.old update/database.sql.gz
  # its own next version, which may differ
  if [ -s update/update.new ]; then
    replace update/update.new update.sh && bash update.sh install
  fi
}

undo() { # <the part that failed>
  say put_back running
  if put_back; then
    say "$1" failed true
    rm -f update/env.old update/compose.old update/database.sql.gz
  else
    # left as it is, with the copies, for whoever looks at it
    say "$1" failed false
  fi
  rm -f update/compose.new update/update.new
}

run() {
  exec >> "$log" 2>&1
  exec 9> update/lock
  flock -n 9 || exit 0
  # the machine was restarted in the middle of one
  if [ -s update/doing ]; then
    { read -r part; read -r from; read -r to; read -r began; } < update/doing
    echo "$(date -u +%FT%TZ) stopped in the middle of: $part"
    case $part in
      download) say download failed true ;;
      backup)
        rm -f update/database.new
        if docker compose up -d && answers; then say backup failed true; else say backup failed false; fi
        ;;
      start) if docker compose up -d && answers; then finish; else undo start; fi ;;
      *) undo start ;;
    esac
  fi

  local request=update/asked/request
  [ -e "$request" ] || [ -L "$request" ] || return 0
  to= began=
  if [ -f "$request" ] && [ ! -L "$request" ]; then
    { read -r to; read -r began; } < <(head -c 200 "$request") || true
  fi
  rm -rf -- "$request"
  if ! [[ $to =~ ^[0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,5}(-[a-z0-9.]{1,20})?$ && $began =~ ^[0-9]{1,15}$ ]]; then
    echo "$(date -u +%FT%TZ) asked for something that is not a version"
    return 0
  fi
  local image
  image=$(value IMAGE)
  from=${image##*:}
  next=${image%:*}:$to

  say download running
  if ! download; then
    rm -f update/compose.new update/update.new
    say download failed true
    return 0
  fi
  say backup running
  if ! back_up; then
    rm -f update/database.new
    if docker compose up -d && answers; then say backup failed true; else say backup failed false; fi
    return 0
  fi
  say start running
  if start; then finish; else undo start; fi
}

case "${1-}" in
  install) shift; install "$@" ;;
  run) run ;;
  *) sed -n '2,7p' "$0"; exit 1 ;;
esac
