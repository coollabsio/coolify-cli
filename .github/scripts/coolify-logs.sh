#!/usr/bin/env bash
# Shows what a failed live test needs to find the cause in Coolify (CI runners only): the log of
# the coolify container, every container (backup and upload helpers too), the commands that
# Coolify's jobs still run, and Laravel's own log.
#
#   .github/scripts/coolify-logs.sh
set -uo pipefail

echo "== Log of the coolify container"
sudo docker logs --tail 300 coolify 2>&1
echo "== Containers"
sudo docker ps -a --format '{{.Names}}\t{{.Image}}\t{{.Status}}'
# A job that hangs waits on one of these: ssh to the server, docker, or mc. The S3 keys reach mc
# on stdin, so they are not in a command line.
echo "== Processes in the coolify container"
sudo docker exec coolify ps -eo pid,etime,args | grep -E 'ssh|docker|mc ' | grep -v grep
echo "== Laravel log"
sudo docker exec coolify tail -n 100 storage/logs/laravel.log
exit 0
