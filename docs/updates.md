# Updates

Installed copies ask `releases/latest/download/latest.json` once a day, by default. A click downloads,
and a second one restarts and installs. To stop the asking: palette, *Check for updates automatically*. The file they fetch must be signed with the key whose
public half is `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`, and for the version
`latest.json` announces. While the key is empty, nothing about updates is offered. Orbis 0.3.0 and
older can't update themselves: those people install the first signed version by hand.

They update themselves: the Windows installer's copy, the macOS app in a writable folder, the
AppImage in a writable folder. The portable `.exe`, the `.deb` and source builds point to the
download page, and so does a Mac app run from the disk image or from the hidden copy macOS makes of a
download that was not moved in Finder.

## Setting up the key (once)

In this order: the secrets, then the public key, then the tag. On your own computer, with the output outside every repository:

    npm run tauri signer generate -- -w "$HOME/.tauri/orbis.key"

It asks for a password; use one. Then, on GitHub in the repository's settings:

- **Environments** → `release`: require your approval, and allow only tags matching `v*`.
- In that environment, not among the repository's secrets: `TAURI_SIGNING_PRIVATE_KEY` = the whole
  text of `orbis.key`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` = the password. No line break at the
  end of either: it breaks signing.
- **Rules** → a tag ruleset for `v*`, so that only you can create, move or delete those tags.
- Paste the text of `orbis.key.pub` into `plugins.updater.pubkey` and commit it.
- Keep `orbis.key` and the password in a password manager and one offline copy.

If the key or password is lost, installed copies can never be updated again: you make a new key, and
everyone downloads Orbis by hand once. If the key leaks, whoever also gets to publish a release can
run code on every installed copy: replace the key at once.

To check that the saved key still signs (from the repository, on a copy of any file):

    npm run tauri signer sign -- -f "$HOME/.tauri/orbis.key" --app-version 0.0.0 "$TEMP/any.txt"
    node scripts/latest-json.mjs --check "$TEMP/any.txt.sig"

## Replacing the key

Installed copies only take what their own key signed, so it takes two releases:

1. Make the new key. Put its public half in `tauri.conf.json` and the old public half in
   `src-tauri/update-key.previous.pub`. Leave the secrets as they are. Release.
2. Put the new private key and password in the secrets and delete `update-key.previous.pub`.
   Release.

Anyone who skipped the release from step 1 downloads by hand once.

## Testing without a public release

Build two throwaway versions that have their own name, key and server. The separate `productName`
matters: it gives them their own install folder. The installer closes the programs running from the
exe it replaces, so your own Orbis is left alone.

1. `npm run tauri signer generate -- -w "$TEMP/orbis-test.key" -p test`
2. Write `test.conf.json` outside the repository:

       { "productName": "OrbisUpdateTest", "mainBinaryName": "orbis-update-test",
         "identifier": "dev.orbis.test", "version": "0.0.1",
         "bundle": { "createUpdaterArtifacts": true },
         "plugins": { "updater": { "pubkey": "<orbis-test.key.pub>",
           "endpoints": ["http://127.0.0.1:8765/latest.json"],
           "dangerousInsecureTransportProtocol": true } } }

3. With `TAURI_SIGNING_PRIVATE_KEY` (the path to `orbis-test.key`) and
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD=test` set, run
   `npm run tauri build -- --bundles nsis --config test.conf.json`, keep the setup file, change the
   version to `0.0.2` and build again.
4. In a temporary folder put the 0.0.2 setup file and this `latest.json`:

       { "version": "0.0.2", "platforms": { "windows-x86_64": {
         "url": "http://127.0.0.1:8765/<setup file>", "signature": "<text of its .sig>" } } }

5. Serve it (`python -m http.server 8765 --bind 127.0.0.1`), install 0.0.1, start it as
   `orbis-update-test.exe -root <empty temp folder>`, and install the update. Check the version
   after the restart, then uninstall.

On Linux do the same with `--bundles appimage` and `linux-x86_64`; on macOS with `--bundles app`
and `darwin-aarch64` or `darwin-x86_64`.
