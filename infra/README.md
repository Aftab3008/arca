# Arca development VM

Arca is developed and executed inside a headless Ubuntu VM. Zed runs on the host and connects to the VM over SSH, so source analysis, Cargo builds, native dependencies, and container tests all use the guest environment.

## Provisioned environment

- Domain: `arca-dev`
- Guest: Ubuntu 24.04 LTS
- Address: `192.168.122.45` (reserved by MAC in libvirt's `default` network)
- SSH alias: `arca-dev`
- Resources: 4 vCPUs, 6 GiB RAM, 4 GiB swap, 64 GiB qcow2 disk
- Repository: `/home/arca/src/arca`
- Arca data: `/home/arca/.local/share/arca`
- Arca state: `/home/arca/.local/state/arca`
- Integration-test storage: `/home/arca/arca-test-data`
- Clean snapshot: `clean-dev-environment`
- Youki reference checkout: `/home/arca/src/youki`
- Validated youki revision: `4b4af1efe9feafcc1ffcc4a9b709ae909719bf01`

The cloud-init source is in `infra/cloud-init/`. It contains a public SSH key, not a private key.

## Daily workflow

Start the VM from the host:

```bash
virsh --connect qemu:///system start arca-dev
```

Connect over SSH:

```bash
ssh arca-dev
```

Open Zed's remote-development command, connect to the SSH host `arca-dev`, and open:

```text
/home/arca/src/arca
```

A terminal opened in that remote project should report:

```bash
hostname
pwd
cargo --version
```

Expected host and path:

```text
arca-dev
/home/arca/src/arca
```

Shut down cleanly from the host:

```bash
virsh --connect qemu:///system shutdown arca-dev
```

Inspect state and address:

```bash
virsh --connect qemu:///system dominfo arca-dev
virsh --connect qemu:///system domifaddr arca-dev --source agent
```

## Validation commands

```bash
ssh arca-dev 'stat -fc %T /sys/fs/cgroup'
ssh arca-dev 'unshare --user --map-root-user id'
ssh arca-dev 'podman run --rm docker.io/library/alpine:latest echo rootless-container-ok'
ssh arca-dev 'cd /home/arca/src/youki && cargo check -p libcontainer'
```

The environment has already passed all four checks.

## Storage rules

Keep image layers, OverlayFS upper/work directories, OCI bundles, runtime state, databases, and snapshots on the guest's native ext4 filesystem. Do not place them on SSHFS, virtiofs, 9p, NFS, or another shared source mount.

The repository itself also lives in the VM. Use Git as the source-of-truth and backup mechanism rather than maintaining two writable working trees.

## Rootless-development security setting

The dedicated guest sets:

```text
kernel.unprivileged_userns_clone=1
kernel.apparmor_restrict_unprivileged_userns=0
```

This deliberately permits unrestricted rootless namespace experiments inside the isolated development VM. Do not copy that sysctl configuration to the host without separately evaluating the security impact.

## VM snapshot

List snapshots:

```bash
virsh --connect qemu:///system snapshot-list arca-dev
```

The `clean-dev-environment` snapshot was taken after Rust, native dependencies, rootless OverlayFS, rootless Podman, and upstream youki `libcontainer` compilation were validated.

Reverting destroys guest changes made after the snapshot. Push or back up source changes before reverting.
