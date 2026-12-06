#!/usr/bin/env bash
# Reset the persistent local QA MariaDB sandbox (`qa_auth`, `qa_characters`)
# in milliseconds instead of cloning `world`/`hotfixes` on every QA run.
# Never touches live `auth`, `characters`, `world`, or `hotfixes` schemas, and
# refuses to mutate schemas while a sandbox world-server is listening.
set -euo pipefail

QA_AUTH_DB="${QA_AUTH_DB:-qa_auth}"
QA_CHAR_DB="${QA_CHAR_DB:-qa_characters}"
QA_WORLD_HOST="${QA_WORLD_HOST:-127.0.0.1}"
QA_WORLD_PORT="${QA_WORLD_PORT:-16885}"
QA_INSTANCE_PORT="${QA_INSTANCE_PORT:-16886}"
QA_REALM_ID="${QA_REALM_ID:-1}"

case "$QA_AUTH_DB" in
  qa_*|rc*) ;;
  *) echo "refusing to reset non-QA auth schema: $QA_AUTH_DB" >&2; exit 2 ;;
esac

case "$QA_CHAR_DB" in
  qa_*|rc*) ;;
  *) echo "refusing to reset non-QA characters schema: $QA_CHAR_DB" >&2; exit 2 ;;
esac

if ! [[ "$QA_WORLD_PORT" =~ ^[0-9]+$ ]] || ! [[ "$QA_INSTANCE_PORT" =~ ^[0-9]+$ ]] || ! [[ "$QA_REALM_ID" =~ ^[0-9]+$ ]]; then
  echo "QA_WORLD_PORT, QA_INSTANCE_PORT, and QA_REALM_ID must be unsigned integers" >&2
  exit 2
fi

case "$QA_WORLD_PORT" in
  1119|8081|8085|8086)
    echo "refusing to target live port: $QA_WORLD_PORT" >&2
    exit 2
    ;;
esac

case "$QA_INSTANCE_PORT" in
  1119|8081|8085|8086)
    echo "refusing to target live port: $QA_INSTANCE_PORT" >&2
    exit 2
    ;;
esac

port_is_listening() {
  local host="$1"
  local port="$2"
  python3 - "$host" "$port" <<'PY'
import socket, sys

host = sys.argv[1]
port = int(sys.argv[2])
sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
sock.settimeout(0.25)
try:
    rc = sock.connect_ex((host, port))
finally:
    sock.close()
sys.exit(0 if rc == 0 else 1)
PY
}

if port_is_listening "$QA_WORLD_HOST" "$QA_WORLD_PORT"; then
  echo "refusing to reset ${QA_AUTH_DB}/${QA_CHAR_DB}: sandbox world-server is currently listening on ${QA_WORLD_HOST}:${QA_WORLD_PORT} (stop it first via tools/qa/sandbox.py stop)" >&2
  exit 2
fi

if port_is_listening "$QA_WORLD_HOST" "$QA_INSTANCE_PORT"; then
  echo "refusing to reset ${QA_AUTH_DB}/${QA_CHAR_DB}: sandbox instance listener is currently active on ${QA_WORLD_HOST}:${QA_INSTANCE_PORT} (stop it first via tools/qa/sandbox.py stop)" >&2
  exit 2
fi

sudo -n mariadb -BN <<SQL
UPDATE \`${QA_CHAR_DB}\`.characters SET online = 0;
UPDATE \`${QA_CHAR_DB}\`.characters SET deleteDate = NULL WHERE guid IN (14, 15, 16, 17, 18);
DELETE FROM \`${QA_CHAR_DB}\`.character_declinedname WHERE guid IN (14, 15, 16, 17, 18);
DELETE FROM \`${QA_CHAR_DB}\`.group_member WHERE memberGuid IN (14, 15, 16, 17, 18);
UPDATE \`${QA_AUTH_DB}\`.account SET online = 0;
UPDATE \`${QA_AUTH_DB}\`.realmlist
   SET address = '127.0.0.1',
       localAddress = '127.0.0.1',
       port = ${QA_WORLD_PORT}
 WHERE id = ${QA_REALM_ID};
SQL

echo "qa-sandbox: reset ${QA_AUTH_DB} + ${QA_CHAR_DB} (realm ${QA_REALM_ID} -> 127.0.0.1:${QA_WORLD_PORT})"
