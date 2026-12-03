#!/usr/bin/env bash
# Starts a throwaway Coolify on this machine for the live tests (tests/live.rs), and prints
# its address and a token. For CI runners only: it writes /data/coolify and uses sudo.
#
#   .github/scripts/coolify-up.sh <version> <commit>
#
# The same steps as Coolify's scripts/install.sh, but every file comes from the release's
# commit on GitHub (install.sh downloads the compose files from a CDN that always serves the
# newest release). Then it turns the API on and creates a root token, so the tests reach
# every command.
#
# Coolify reaches its own host over SSH (the "localhost" server). As install.sh does, the script
# lets the key in /data/coolify/ssh/keys log in as root on this runner. It also makes a second
# key that the server test uses to add this runner as another server.
#
# Output (key=value lines, for $GITHUB_ENV): COOLIFY_URL, COOLIFY_TOKEN (root), the tokens for the
# tests of permissions and teams (COOLIFY_TOKEN_READ, _WRITE, _DEPLOY, _SENSITIVE, _EXPIRED,
# _OTHER, and COOLIFY_OTHER_TEAM), the S3 storage for the backup tests (COOLIFY_TEST_S3_ENDPOINT,
# _BUCKET, _KEY, _SECRET), and for the server
# test COOLIFY_TEST_SSH_HOST (this runner as the Coolify container reaches it, other than
# host.docker.internal) and COOLIFY_TEST_SSH_KEY_FILE (the file of that key).
set -euo pipefail

version="${1:?version, e.g. v4.7.10}"
commit="${2:?the full commit of the version}"
[[ "$commit" =~ ^[0-9a-f]{40}$ ]] || { echo "not a full commit: $commit" >&2; exit 1; }

base=/data/coolify
source_dir="$base/source"
env_file="$source_dir/.env"
raw="https://raw.githubusercontent.com/coollabsio/coolify/$commit"

sudo mkdir -p "$source_dir" "$base"/{ssh/keys,ssh/mux,applications,databases,services,backups,images,proxy}
for file in docker-compose.yml docker-compose.prod.yml .env.production; do
	sudo curl -fsSL --retry 3 "$raw/$file" -o "$source_dir/$file"
done

# SSH into this runner as root with keys only, for Coolify's servers.
if ! systemctl is-active --quiet ssh; then
	sudo apt-get update -qq >&2
	sudo apt-get install -y -qq openssh-server >&2
fi
# sshd takes the first value it reads, so this file must sort before the image's own files.
printf 'PermitRootLogin prohibit-password\nPubkeyAuthentication yes\n' |
	sudo tee /etc/ssh/sshd_config.d/00-coolify-ci.conf >/dev/null
sudo systemctl restart ssh
sudo install -d -m 700 /root/.ssh
# The runner's authorized_keys can end without a newline: start each key on a new line.
authorize() { sudo sh -c '{ echo; cat "$1"; } >> /root/.ssh/authorized_keys && chmod 600 /root/.ssh/authorized_keys' sh "$1"; }

# The key of the localhost server, as install.sh makes it. Coolify loads it while it starts
# (ProductionSeeder), so it must exist before "docker compose up".
localhost_key="$base/ssh/keys/id.root@host.docker.internal"
sudo ssh-keygen -t ed25519 -a 100 -f "$localhost_key" -q -N "" -C coolify
authorize "$localhost_key.pub"

# The key for the server test (not given to Coolify here: the test adds it with
# "coolify private-key add"). The test reads the file, so it stays after this script.
test_key_dir="$(mktemp -d)"
ssh-keygen -t ed25519 -f "$test_key_dir/id" -q -N "" -C coolify-cli-tests
authorize "$test_key_dir/id.pub"

# The .env of the release with fresh secrets, as install.sh fills it. Built in a temporary file
# (plain POSIX awk: the runner's awk is mawk), then installed as root.
env_tmp="$(mktemp)"
trap 'rm -f "$env_tmp" "$env_tmp.new"' EXIT
cp "$source_dir/.env.production" "$env_tmp"
set_env() {
	KEY="$1" VALUE="$2" awk '
		index($0, ENVIRON["KEY"] "=") == 1 { $0 = ENVIRON["KEY"] "=" ENVIRON["VALUE"]; done = 1 }
		{ print }
		END { if (!done) print ENVIRON["KEY"] "=" ENVIRON["VALUE"] }
	' "$env_tmp" >"$env_tmp.new"
	mv "$env_tmp.new" "$env_tmp"
}
set_env APP_ID "$(openssl rand -hex 16)"
set_env APP_KEY "base64:$(openssl rand -base64 32)"
set_env DB_PASSWORD "$(openssl rand -hex 32)"
set_env REDIS_PASSWORD "$(openssl rand -hex 32)"
set_env PUSHER_APP_ID "$(openssl rand -hex 32)"
set_env PUSHER_APP_KEY "$(openssl rand -hex 32)"
set_env PUSHER_APP_SECRET "$(openssl rand -hex 32)"
set_env PUSHER_BACKEND_PORT 6001
set_env AUTOUPDATE false
# The live tests send far more than the default 200 requests per minute (config/api.php).
set_env API_RATE_LIMIT 1000000
# The tests that prove a refusal get many 403 answers on purpose. 30 failed requests a minute
# (the default) would block the token for some minutes (since Coolify v4.7).
set_env API_FAILED_REQUEST_RATE_LIMIT 1000000
# The root user (RootUserSeeder): the password needs upper and lower case, a digit and a
# symbol, and must not be in a known breach list, so it is random.
# Quoted as install.sh quotes them (dotenv).
set_env ROOT_USERNAME "'live-tests'"
set_env ROOT_USER_EMAIL "'live@example.com'"
set_env ROOT_USER_PASSWORD "'Ci-$(openssl rand -hex 24)-1!'"
sudo install -m 600 "$env_tmp" "$env_file"

# Owned by the user the coolify container runs as, as install.sh does.
sudo chown -R 9999:root "$base"/{source,ssh,images}
sudo chmod -R 700 "$base"/{source,ssh,images}

sudo docker network inspect coolify >/dev/null 2>&1 || sudo docker network create --attachable coolify >/dev/null
echo "Starting Coolify ${version}" >&2
sudo LATEST_IMAGE="${version#v}" docker compose --env-file "$env_file" \
	-f "$source_dir/docker-compose.yml" -f "$source_dir/docker-compose.prod.yml" \
	up -d --wait --wait-timeout 600 >&2

# Turn the API on (off by default in production) and create the token. The root team and user
# are seeded while Coolify starts, so try for a while. Before v4.7 the seeder checks the email's
# mail DNS records (RootUserSeeder: email:rfc,dns) and example.com has none, so it skips the
# root user: then create it here, as the seeder would.
# shellcheck disable=SC2016 # PHP code: each $ is PHP's, not the shell's
php='
$settings = App\Models\InstanceSettings::findOrFail(0);
$settings->is_api_enabled = true;
// Coolify refuses an endpoint at a private address (since v4.7). The S3 storage of the backup
// tests has one (this runner): allow the private networks.
if (Illuminate\Support\Facades\Schema::hasColumn("instance_settings", "webhook_allowed_internal_hosts")) {
    $settings->webhook_allowed_internal_hosts = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"];
}
$settings->save();
$team = App\Models\Team::findOrFail(0);
$user = App\Models\User::find(0);
if (! $user) {
    $user = (new App\Models\User)->forceFill(["id" => 0, "name" => "live-tests", "email" => "live@example.com",
        "password" => Illuminate\Support\Facades\Hash::make(Illuminate\Support\Str::random(40))]);
    $user->save();
}
if (! $user->teams()->where("team_id", 0)->exists()) {
    $user->teams()->attach($team, ["role" => "owner"]);
}
echo "ROOT=", $user->createToken("live-tests", ["root"], null, 0)->plainTextToken, PHP_EOL;
// For the tests of permissions and teams (tests/live_access.rs): tokens of the root team with
// fewer abilities, one that is expired, and a second user with a team of its own, who is also
// a member of the root team.
$limited = ["READ" => ["read"], "WRITE" => ["read", "write"], "DEPLOY" => ["read", "deploy"],
    "SENSITIVE" => ["read", "read:sensitive"]];
foreach ($limited as $name => $abilities) {
    echo $name, "=", $user->createToken("live-" . strtolower($name), $abilities, null, 0)->plainTextToken, PHP_EOL;
}
echo "EXPIRED=", $user->createToken("live-expired", ["root"], now()->subDay(), 0)->plainTextToken, PHP_EOL;
$other = App\Models\User::where("email", "other@example.com")->first();
if (! $other) {
    $other = (new App\Models\User)->forceFill(["name" => "clitest-other", "email" => "other@example.com",
        "password" => Illuminate\Support\Facades\Hash::make(Illuminate\Support\Str::random(40))]);
    $other->save();
}
$own = $other->teams()->where("team_id", "!=", 0)->first();
if (! $own) {
    $own = App\Models\Team::create(["name" => "clitest-other team", "personal_team" => false]);
    $other->teams()->attach($own, ["role" => "owner"]);
}
if (! $other->teams()->where("team_id", 0)->exists()) {
    $other->teams()->attach($team, ["role" => "member"]);
}
echo "OTHER=", $other->createToken("live-other", ["read", "write", "delete", "deploy", "read:sensitive"], null, $own->id)->plainTextToken, PHP_EOL;
echo "OTHER_TEAM=", $own->id, PHP_EOL;
'
token=""
tinker_output=""
for _ in $(seq 1 60); do
	tinker_output="$(sudo docker exec coolify php artisan tinker --execute "$php" 2>&1 || true)"
	token="$(sed -n 's/^ROOT=//p' <<<"$tinker_output" | tail -n1)"
	# The last line of the PHP code: with it, every token is there.
	[ -n "$token" ] && grep -q '^OTHER_TEAM=' <<<"$tinker_output" && break
	token=""
	sleep 5
done
[ -n "$token" ] || { printf 'Could not create an API token. Last tinker output:\n%s\n' "$tinker_output" >&2; exit 1; }

url="http://localhost:8000"
# The tests must run on the version that the job names, not on another image.
running="$(curl -fsS --retry 10 --retry-all-errors --retry-delay 3 -H "Authorization: Bearer $token" "$url/api/v1/version")"
if [ "$running" != "${version#v}" ]; then
	echo "Coolify says it is $running, but the job is for $version." >&2
	exit 1
fi
echo "Coolify $running runs." >&2

# Prove that Coolify's container reaches this runner over SSH with the test key. (Coolify loads
# the localhost key into its database while it starts and removes the file; sshd's log shows its
# own login.) The test host is the gateway of the coolify network: the same machine, but not the
# address of the localhost server (Coolify refuses two servers with the same IP and port).
test_host="$(sudo docker network inspect coolify -f '{{(index .IPAM.Config 0).Gateway}}')"
sudo docker cp "$test_key_dir/id" coolify:/tmp/test-key
sudo docker exec -u root coolify chmod 600 /tmp/test-key
ssh_check() {
	sudo docker exec -u root coolify ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o BatchMode=yes \
		-o ConnectTimeout=10 -i "$1" "root@$2" true && return
	echo "SSH from Coolify to root@$2 failed. sshd settings and log:" >&2
	sudo sshd -T | grep -iE '^(permitrootlogin|pubkeyauthentication|authorizedkeysfile|strictmodes) ' >&2
	sudo ls -la /etc/ssh/sshd_config.d /root/.ssh >&2
	echo "authorized_keys lines with a coolify key: $(sudo grep -c ' coolify' /root/.ssh/authorized_keys)" >&2
	sudo ssh-keygen -lf /root/.ssh/authorized_keys >&2 || true
	sudo docker exec -u root coolify ssh -vvv -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o BatchMode=yes \
		-o ConnectTimeout=10 -i "$1" "root@$2" true 2>&1 | grep -iE 'identity|offer|key|auth|denied|load' | tail -40 >&2 || true
	sudo journalctl -u ssh --no-pager -n 30 >&2
	return 1
}
ssh_check /tmp/test-key "$test_host"
sudo docker exec -u root coolify rm -f /tmp/test-key
echo "Coolify's container reaches this runner over SSH at $test_host" >&2

# An S3 storage for the backup tests (tests/live_backups.rs), with keys of this run and one
# bucket. The same images as in Coolify's own development setup (docker-compose-maxio.dev.yml).
# MinIO runs on the network of this runner and Coolify gets the address $test_host, as a real
# S3 is outside Docker: every container reaches it. On the coolify network it would be out of
# reach for the upload helper of a volume backup, which runs on Docker's default network:
# Docker drops traffic between its networks, and the upload waits until the backup times out.
s3_key="clitest$(openssl rand -hex 6)"
s3_secret="$(openssl rand -hex 20)"
# A registry can end a download early (EOF): pull each image with a few tries first.
for image in ghcr.io/coollabsio/minio:RELEASE.2025-10-15T17-29-55Z ghcr.io/coollabsio/mx:0.1.0; do
	for try in 1 2 3; do
		sudo docker pull --quiet "$image" >&2 && break
		[ "$try" -lt 3 ] || exit 1
		sleep 10
	done
done
sudo docker run -d --name clitest-s3 --network host \
	-e MINIO_ACCESS_KEY="$s3_key" -e MINIO_SECRET_KEY="$s3_secret" \
	ghcr.io/coollabsio/minio:RELEASE.2025-10-15T17-29-55Z server /data --address :9000 >/dev/null
# shellcheck disable=SC2016 # The variables are for the shell in the container.
sudo docker run --rm --network host -e KEY="$s3_key" -e SECRET="$s3_secret" --entrypoint /bin/sh \
	ghcr.io/coollabsio/mx:0.1.0 -c '
		mc alias set local http://127.0.0.1:9000 "$KEY" "$SECRET" >/dev/null
		# The alias does not connect, so wait with a command that does, until MinIO answers.
		for _ in $(seq 1 60); do
			mc mb local/clitest --ignore-existing >/dev/null 2>&1 && exit 0
			sleep 2
		done
		mc mb local/clitest --ignore-existing' >&2

echo "COOLIFY_URL=$url"
echo "COOLIFY_TEST_S3_ENDPOINT=http://$test_host:9000"
echo "COOLIFY_TEST_S3_BUCKET=clitest"
echo "COOLIFY_TEST_S3_KEY=$s3_key"
echo "COOLIFY_TEST_S3_SECRET=$s3_secret"
echo "COOLIFY_TOKEN=$token"
for name in READ WRITE DEPLOY SENSITIVE EXPIRED OTHER; do
	echo "COOLIFY_TOKEN_$name=$(sed -n "s/^$name=//p" <<<"$tinker_output" | tail -n1)"
done
echo "COOLIFY_OTHER_TEAM=$(sed -n 's/^OTHER_TEAM=//p' <<<"$tinker_output" | tail -n1)"
echo "COOLIFY_TEST_SSH_HOST=$test_host"
echo "COOLIFY_TEST_SSH_KEY_FILE=$test_key_dir/id"
