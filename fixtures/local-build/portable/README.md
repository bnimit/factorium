# Run this private app

Check the tar SHA-256 against the receipt before extracting to a new private folder. Use a single-user development machine and fictional entries. The application has its own Rust service and temporary PostgreSQL database. It requires no studio, account, external API or shared database.

## Prepare once

Use Python 3.10+, Docker with the default Unix socket, and Linux containers. Obtain the three image digests listed in manifest.json with `docker pull` on a connected machine. For offline use, transport those images with docker save and load. The offline dependency folder must contain `local-vendor` and `product-cache`. To prepare it separately on the same architecture use Rust 1.94 and npm with the included locks.

```sh
mkdir -p ../dependencies
cargo vendor --locked --versioned-dirs --manifest-path server/Cargo.toml ../dependencies/local-vendor
npm ci --ignore-scripts --no-fund --no-audit --os=linux --cpu=arm64 --libc=musl --cache ../dependencies/product-cache
```

Use x64 for the npm CPU on Intel or AMD. Copy only the prepared dependencies to the offline machine. Keep them outside the project. The start command verifies files, runs UI and service tests and builds both parts without downloads.

```sh
python3 -B project.py run ../dependencies
```

Open the private loopback link printed by the command. Stop with Ctrl+C. Each start creates a fresh 15-minute session. The service saves successful writes to a private, unencrypted local file in .data. Protect that directory and any backups. Restart with the same command. With the app stopped, use `python3 -B project.py backup ../copy.json` and `python3 -B project.py restore ../copy.json`. Restore checks the project and preserves the displaced snapshot in .data. Keep the original package and a separate backup. Lost backups cannot be recreated.

## Use the app

See manifest.json for the included app and options. For a journal, choose a day and mood, optionally add a note, then save. Select an existing day to correct it. When tags are enabled, give a day a short tag and use the filter buttons to narrow recent entries. All days clears the filter. In the bill calculator, enter a label and price, then add the item. Spare cents go to the first people in order. Reload to check your saved data. seed.json provides a fictional example for manual entry.

## Files and rights

The app owns its React view, CSS, inline artwork, Rust service, tests and numbered SQL migrations. Fonts are supplied by your system. The original files are for private use. See LICENSE.txt. Third-party software retains its own terms. Review dependency licenses in the lockfiles and prepared packages before distributing. Do not distribute the data folder or private links. This is an offline exercise with no public hosting or production approval.
