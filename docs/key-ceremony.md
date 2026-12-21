# Key ceremony

How a publisher (for example the Barley project) creates the keys that apps trust. This guide uses the `sheaf` tool; SPEC.md §9.2 has the details.

## The keys

| Key | Made and kept | Used for | How often |
|---|---|---|---|
| **Root** | On an offline machine; kept on encrypted media, with a backup | Certifying the keys below; signing trust updates | Rarely: new keys, revocations |
| **Publisher** | On the build machine | Signing packs (`sheaf pack --key`) | Each release of a resource |
| **Repository** | On the machine that builds catalogues | Signing catalogues (`sheaf repo build --key`) | Each catalogue update |
| **Release** (only for an app that updates itself) | On the machine that publishes the app | Signing the app's own releases | Each app release |

Apps ship only the root's public line. The other keys carry certificates from the root inside every pack, catalogue and release file. You can therefore replace them without updating any device.

### Why only the root is offline

The other keys have to be used often, so they live on an online machine. If that machine is compromised, the root revokes them and certifies replacements with a trust update, and devices pick it up without an app update. That recovery works only because the root was never on the compromised machine.

A stolen root has no such remedy: its holder can certify keys of their own and sign trust updates, and only a new app release can replace it. So the root is made offline and never leaves offline machines and encrypted media.

For the same reason, the other keys are made on the online machine. Only their public halves travel to the offline machine to be certified, so no secret key ever crosses on a USB stick.

### Why releases have a key of their own

A stolen publisher or repository key can only offer resources, which apps never run as code. A stolen release key could offer a program. So it is a separate key: only the root can grant it (adding someone's key to a trust store never does), and its certificate is for releases alone. If you can, keep it on a different machine or account from the other two.

## What you need

- A computer that will **never** go online during or after the ceremony. A laptop booted from a live USB (for example Tails in Offline Mode, or a Debian live image) is fine. Tails keeps its home folder in memory and wipes it at shutdown.
- Two USB sticks for encrypted backups of the root key (LUKS or VeraCrypt), stored in different places. On Tails, make LUKS volumes with Disks: format the stick, add an Ext4 partition and tick "Password protect volume (LUKS)". Keep the passphrase on paper away from the sticks: losing it loses the root.
- A transfer stick to carry public files between the machines.
- The `sheaf` binary, built from a tagged release on the online machine and copied over on the transfer stick. Write down its SHA-256 on paper and check it on the offline machine.

Key files are not passphrase-protected yet. On the online machine, keep them in a folder only you can read (mode 0700), outside every source repository. Offline, the encrypted media are their protection.

## Steps

### 1. Online machine: make the signing keys

```sh
mkdir -m 700 keys && cd keys
sheaf keygen --name "Barley Publisher 2026" -o publisher
sheaf keygen --name "Barley Repository 2026" -o repository
sheaf keygen --name "Barley Releases 2026" -o release
```

Copy `publisher.pub`, `repository.pub`, `release.pub` and the `sheaf` binary to the transfer stick. The `.key` files stay where they are.

### 2. Offline machine: make the root and certify

```sh
sha256sum sheaf          # compare with the paper
sheaf keygen --root --name "Barley Project Root" -o root
sheaf cert --root root.key --subject publisher.pub  --role publisher  -o publisher.cert
sheaf cert --root root.key --subject repository.pub --role repository -o repository.cert
sheaf cert --root root.key --subject release.pub    --role release    -o release.cert
sha256sum root.pub
```

1. Copy `root.key` and `root.pub` to both encrypted backup sticks, and check the copies with `sha256sum`. On a live system, shutting down removes the working copy. On an installed system, delete it, or keep that disk only if it is encrypted.
2. Write the root's key id and fingerprint (printed by `keygen`) and the SHA-256 of `root.pub` on paper. Keep a copy with each backup.
3. Copy **only** `root.pub`, `publisher.cert`, `repository.cert` and `release.cert` to the transfer stick. Check that `root.key` is not on it.

### 3. Online machine: finish

Put `root.pub` and the three `.cert` files in the `keys` folder beside the three `.key` files, then wipe the transfer stick. Check the root's line against the paper with `sha256sum root.pub` before shipping it.

The publisher, repository and release keys need no backup. If one is lost, make a new one and have the root certify it.

### Stricter: a publisher key that stays offline

If packing is rare, you can make the publisher key on the offline machine too, keep it on the encrypted sticks, and carry `.sheaf` files there to run `sheaf pack`. A compromised online machine then cannot sign packs at all, but every release needs a trip to the offline machine.

## Publishing

```sh
sheaf pack bsb.sheaf -o bsb.sheafpack --key publisher.key --cert publisher.cert --sequence 1
sheaf repo build *.sheafpack -o site --name "Barley library" --key repository.key --cert repository.cert --sequence 1
```

Ship `root.pub`'s line (`sheaf-root ed25519 …`) as the app's default trust store.

## When a key is lost or stolen

Make the replacement on the online machine, as in step 1, and carry its `.pub` to the offline machine:

```sh
sheaf keygen --name "Barley Publisher 2026b" -o publisher2
```

On the offline machine, sign a trust update that revokes the lost key, and certify the replacement:

```sh
sheaf trust-update build --root root.key --sequence 1 \
    --note "Revoke Publisher 2026 (laptop stolen)" \
    --line "revoked ed25519 <base64 of the lost key> laptop stolen" \
    -o trust.sheaftrust
sheaf cert --root root.key --subject publisher2.pub --role publisher -o publisher2.cert
```

Put `trust.sheaftrust` in the repository folder, on mirrors and on USB copies. Apps apply it wherever they find it; offline devices apply it the next time they see a copy. Increase `--sequence` with every update.

To replace the root itself, have the old root sign an update that adds the new root (`--lines-from newroot.pub`). Revoke the old root later, once devices have had time to receive the new one.

## Practice first

On the offline machine, run the whole ceremony once with throwaway keys (names ending "(test)"), making all the keys there. Pack a small `.sheaf` file and build a repository with them, then check that `sheaf repo verify site --trust root.pub` reports the pack as "certified by" the root. Then revoke the throwaway publisher key and confirm the pack is refused:

```sh
sheaf trust-update build --root root.key --sequence 1 --note "Practice revocation" \
    --line "revoked $(cut -d' ' -f2,3 publisher.pub) practice" -o revoke.sheaftrust
cp root.pub trust.txt
sheaf trust-update apply revoke.sheaftrust --trust trust.txt
sheaf repo verify site --trust trust.txt    # FAIL … REVOKED key
```

Delete the throwaway keys afterwards.
