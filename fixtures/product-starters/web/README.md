# Private browser project

This is an initial React and TypeScript scaffold. The screen labels and requirements in `src/project.json` describe the requested work. No domain behavior has been implemented.

Use Node 22.24.0 on Linux with a trusted npm cache prepared for the locked dependencies. Run `sh ci.sh` in an isolated workspace. The script installs from the cache with lifecycle scripts disabled, tests the migration against a simulated IndexedDB and builds static assets in `dist/`. Serve only from a dedicated private secure origin. Never reuse an origin across versions. No credentials are required.

The app uses a version-specific IndexedDB store. Clear the site's storage to delete all its data. Review settings.example.json before choosing an origin. Keep CI, dependency locks, migrations and tests under separate review.
