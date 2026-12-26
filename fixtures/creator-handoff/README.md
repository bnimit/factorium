# Private counter

Use this snapshot only after independent signature, receipt and inventory verification against the values obtained outside the archive. Never execute a downloaded verifier to establish trust. Use an empty disposable Linux environment without credentials, host mounts or external networking. No model, account or project service is needed.

## Build and test

Use the pinned Node 22 Linux image identified in manifest.json with its bundled npm. Supply only an approved, offline npm cache matching the SHA-512 entries in app/package-lock.json for the target architecture. Set npm_config_cache to that directory. Start in the extracted root. In a disposable copy run the public rule tests.

```sh
cd app
npm ci --offline --ignore-scripts --no-fund --no-audit
node --test src/domain.test.mjs
```

Discard that copy. In a second fresh copy run the following from the root. This installs locked packages offline, checks imports and types, builds the static app and verifies its distribution. Missing cache entries or mismatched bytes must stop the check. Request an approved cache or a fresh signed package. Never edit the lockfile to make it pass.

```sh
sh verify.sh
```

## Start

On the same isolated machine and inside the built directory run this from the root.

```sh
node serve.mjs
```

Open http://127.0.0.1:4173/ in a dedicated local browser profile. Stop with Ctrl+C. A port conflict means another program is using this origin. Stop and check before opening it. See GUIDE.md for use and recovery. See ARCHITECTURE.md for independent reproduction.
