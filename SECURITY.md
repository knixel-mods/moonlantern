# Security

## Reporting a problem

If you find a security problem in MoonLantern, please report it privately instead of opening a public issue:

1. Go to the [Security tab](https://github.com/knixel-mods/moonlantern/security) of this repository.
2. Click **Report a vulnerability** and describe what you found, how to reproduce it, and which MoonLantern version you used.

Only the maintainer can see the report. You'll get an answer as soon as possible, and once a fix is out you're welcome to be credited in the release notes.

Examples of what counts: a mod, pack or order file that can write outside the game's folders or MoonLantern's own folders, a download that is installed without being checked, or personal data that ends up somewhere it shouldn't.

## Supported versions

Only the newest release gets fixes. MoonLantern can update itself from **About → Check for updates**.

## What MoonLantern does to protect you

- Every release has a `.sha256` file. The built-in updater checks it before installing, and you can check it yourself (see the README).
- The Script Extender is only downloaded from Norbyte's own GitHub releases, and checked against the SHA-256 fingerprint GitHub lists for it.
- Multiplayer packs are checked file by file (SHA-256) before anything is installed, file names can't point outside the Mods folder, and unpacking stops above 8 GB.
- It never asks for admin rights; everything stays in your own home folder.
- Network use is listed under **Internet** in the README, and the start-up checks can be turned off in Settings.

These checks catch broken or swapped downloads. They can't protect against a hacked GitHub account, so releases aren't signed yet; that's planned before version 1.0.
