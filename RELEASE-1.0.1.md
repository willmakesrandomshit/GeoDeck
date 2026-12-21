# GeoDeck 1.0.1 — Windows x64

## Draft release notes

This patch brings the security fixes from PR #15 to the Windows build.
It validates mod identifiers and backup filenames, requires checksums
for supported software downloads, limits download size, and updates
ZIP handling. The updater skips prereleases, checks that published
hashes agree and stages verified updates before replacing a previous
download.

Close GeoDeck before replacing the executable. Keep your existing
configuration and vault key. Back up important saves separately.
Use the standalone EXE or extract GeoDeck.exe from the ZIP.
Compare the result of the following command with the matching entry in
SHA256SUMS.txt before opening the standalone download.

    Get-FileHash -Algorithm SHA256 -LiteralPath .\GeoDeck-1.0.1-windows-x64.exe

For the ZIP, hash the ZIP itself and use its own entry. Checksums
verify file integrity. They do not independently authenticate a publisher.

## Maintainer checklist — exclude from public notes

1. Review the source delta against 1265176. Require Windows and Linux CI
   on the reviewed main commit. Check dependency advisories and signing
   status. The candidate workflow is manual and has no publishing rights.
2. After approval, request a candidate from main with version 1.0.1 and
   the full reviewed SHA before creating any tag. Keep the run ID, source
   SHA, toolchain and lockfile hash with the artifact evidence. Download
   the Actions artifact and unpack the outer archive into an empty folder.
   Run Python 3.11+ from the source root with
   `python packaging/verify_candidate.py dist 1.0.1` on those five files.
   If signing is introduced, sign before packaging and rerun verification.
3. In a disposable Windows profile, test clean launch, settings persistence,
   existing 1.0.0 data, DPAPI backup and restore under the same account,
   mod import, offline startup and game detection. Check the displayed
   version and icon. A zero self-check exit code alone proves only that
   the diagnostic routine completed. Review the actual results.
4. Use an isolated release fixture for the 1.0.0 updater. Confirm it selects
   GeoDeck-1.0.1-windows-x64.exe and successfully verifies its hash.
   Confirm 1.0.1 offers no update for itself. Never distribute an incomplete
   release. The old client can accept missing checksum metadata.
5. Obtain separate approval to tag exactly the reviewed commit and to
   publish. Verify the peeled tag SHA. Stop if that release already exists.
   Use the five reviewed files without rebuilding. Publish as stable only
   after reviewing the draft and all assets. Download the published assets
   to a clean folder, repeat verification, compare the hashes to the
   approved record and check discovery with both clients.

## Recovery

Stop distribution on digest disagreement, startup failure, update loops,
vault access failure or data loss. Preserve the files, logs and hashes.
Changing the latest marker alone does not stop clients scanning releases.
Seek approval before withdrawing a release or notifying users. Never move
the public tag or replace its bytes silently. Prefer a corrected 1.0.2.
Preserve settings, saves and the existing key. Restore from verified copies
in the original account. Treat 1.0.0 as a temporary offline recovery option
only because it predates PR #15. Avoid imports and updates on that build.
