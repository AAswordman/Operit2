#!/usr/bin/env bash
set -euo pipefail

# Builds the node image from a trusted standalone Linux CLI release archive.
build_image() (
    context=$(mktemp -d)
    trap 'rm -rf -- "$context"' EXIT
    tar -xOzf "$1" -- operit2 > "$context/operit2"
    test -s "$context/operit2"
    cp -- "$(dirname -- "${BASH_SOURCE[0]}")/start-node.sh" "$context/"
    podman build --layers=true --force-rm --iidfile "$context/image-id" "${@:3}" \
        --file "$(dirname -- "${BASH_SOURCE[0]}")/Containerfile" "$context"
    image_id=$(cat -- "$context/image-id")
    if [[ $2 != localhost/operit-node:local ]]; then
        expected=${2##*:}
        if [[ $expected =~ ^(.+)-build\.[0-9]+$ ]]; then
            expected=${BASH_REMATCH[1]}
        fi
        reported=$(podman run --rm --pull=never --network=none --read-only --cap-drop=all \
            --security-opt=no-new-privileges --entrypoint /usr/local/bin/operit2 "$image_id" gateway managed-version)
        [[ $reported == "$expected" ]] || { printf 'Kernel binary version does not match the image tag.\n' >&2; exit 1; }
    fi
    podman tag "$image_id" "$2"
)

# Creates a container with one private named volume and an isolated network namespace.
create_node() {
    local managed=()
    if [[ $# -ge 1 ]]; then
        : "${OPERIT_EGRESS_DIRECTORY:?Managed workloads require the manager egress sockets}"
        : "${OPERIT_EGRESS_HOSTS:?Managed workloads require approved egress hosts}"
        : "${OPERIT_EGRESS_ROUTES:?Managed workloads require approved egress routes}"
        managed=(--secret "$1,target=operit-relay,uid=10001,gid=10001,mode=0400"
            --env OPERIT_MANAGED_RELAY_FILE=/run/secrets/operit-relay
            --env "OPERIT_EGRESS_ROUTES=$OPERIT_EGRESS_ROUTES"
            --volume "$OPERIT_EGRESS_DIRECTORY:/run/operit-egress:ro,z"
            --sysctl net.ipv4.ip_unprivileged_port_start=0
            --label app.operit.managed=true --label "app.operit.generation=$generation")
        if [[ $# == 2 ]]; then
            managed+=(--label "app.operit.kernel=$2")
        fi
        local host
        for host in $OPERIT_EGRESS_HOSTS; do
            managed+=(--add-host "$host")
        done
        if [[ -n ${OPERIT_HOST_EXPORT_SNAPSHOT:-} ]]; then
            managed+=(--volume "$OPERIT_HOST_EXPORT_SNAPSHOT:/mnt/operit-host:ro,nosuid,nodev,noexec,z")
        fi
    fi
    podman run --detach --init --pull=never --name "$node" --hostname "$(hostname -s)" \
        --userns=keep-id:uid=10001,gid=10001 --user=10001:10001 \
        --cap-drop=all --security-opt=no-new-privileges \
        --network=none --http-proxy=false --read-only --read-only-tmpfs=false \
        --tmpfs /tmp:rw,nosuid,nodev,size=128m,mode=1777 \
        --tmpfs /run:rw,nosuid,nodev,noexec,size=16m,mode=0755 \
        --shm-size=64m --memory=1g --memory-swap=1g --cpus=2 --pids-limit=256 \
        --log-driver=k8s-file --log-opt=max-size=10mb \
        --mount "type=volume,source=$node,destination=/var/lib/operit,nosuid,nodev" \
        "${managed[@]}" \
        "$image"
}

if [[ $(podman info --format '{{.Host.Security.Rootless}}/{{.Host.CgroupsVersion}}') != true/v2 ]]; then
    printf 'Operit requires rootless Podman with cgroup v2.\n' >&2
    exit 1
fi

if [[ $# == 2 && $1 == build ]]; then
    build_image "$2" localhost/operit-node:local
    exit
fi

if [[ $# == 4 && $1 == install-kernel ]]; then
    version=$2
    [[ ${#version} -le 64 && $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[a-z0-9]+([.-][a-z0-9]+)*)?$ && $4 =~ ^[0-9a-f]{64}$ ]] || exit 2
    read -r checksum _ < <(sha256sum -- "$3")
    [[ $checksum == "$4" ]] || { printf 'Kernel archive checksum mismatch.\n' >&2; exit 1; }
    exec 9>"${XDG_RUNTIME_DIR:?}/operit-kernel-install.lock"
    flock -x 9
    image="localhost/operit-node:$version"
    if podman image exists "$image"; then
        [[ $(podman image inspect --format '{{index .Labels "app.operit.archive-sha256"}}' "$image") == "$checksum" ]] || {
            printf 'This kernel version is already installed with a different archive.\n' >&2
            exit 1
        }
        exit
    fi
    build_image "$3" "$image" --label app.operit.kernel="$version" --label app.operit.archive-sha256="$checksum"
    exit
fi

if [[ $# -lt 2 || ! $2 =~ ^[a-z0-9][a-z0-9-]{0,31}$ ]]; then
    printf 'Usage: bash operit-manager.sh build CLI.tar.gz | install-kernel VERSION CLI.tar.gz SHA256 | {create,start,stop,remove,status} workspace | cli workspace [arguments...] | {backup,restore} workspace ARCHIVE\n' >&2
    exit 2
fi

node="operit-node-$2"
image=localhost/operit-node:local
case "$1" in
    create) create_node ;;
    provision)
        [[ $# -ge 3 && $# -le 4 && $2 =~ ^[0-9a-f]{24}$ && $3 =~ ^[1-9][0-9]{0,8}$ ]] || exit 2
        if [[ $# == 4 ]]; then
            [[ $4 =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[a-z0-9]+([.-][a-z0-9]+)*)?$ ]] || exit 2
            image="localhost/operit-node:$4"
        fi
        generation=$3
        secret="$node-$generation"
        podman secret create --replace "$secret" - >/dev/null
        create_node "$secret" "${@:4}"
        ;;
    start) podman start "$node" ;;
    stop) podman stop "$node" ;;
    remove) podman rm "$node" ;;
    status) podman exec "$node" operit2 gateway status --json ;;
    cli) shift 2; podman exec -i "$node" operit2 cli "$@" ;;
    backup)
        [[ $# == 3 && ! -e $3 ]]
        running=$(podman ps --filter "volume=$node" --format '{{.Names}}')
        if [[ -n $running ]]; then
            printf 'Stop the workspace before exporting its volume.\n' >&2
            exit 1
        fi
        umask 077
        backup_path=$(mktemp -- "$3.part.XXXXXXXX")
        trap 'rm -f -- "$backup_path"' EXIT
        podman volume export --output "$backup_path" "$node"
        ln -T -- "$backup_path" "$3"
        ;;
    restore)
        [[ $# == 3 && -f $3 ]]
        podman volume create --ignore=false "$node" >/dev/null
        if ! podman volume import "$node" "$3"; then
            podman volume rm "$node" >/dev/null
            exit 1
        fi
        ;;
    *) printf 'Unknown manager command: %s\n' "$1" >&2; exit 2 ;;
esac
