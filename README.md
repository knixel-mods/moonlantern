<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark-theme.png">
    <img src="docs/logo-light-theme.png" alt="MoonLantern" width="420">
  </picture>
</p>

<p align="center">A mod manager for <b>Baldur's Gate 3 on Linux</b>.<br>
It finds your game on its own, shows your mods and their load order, and writes the order the game reads.</p>

<p align="center">
  <a href="https://github.com/knixel-mods/moonlantern/releases/latest">Download</a> ·
  <a href="#install">Install</a> ·
  <a href="https://github.com/knixel-mods/moonlantern/issues">Report a problem</a>
</p>

![MoonLantern's main window: the load order on the left, installed but inactive mods in the middle, and the selected mod's details on the right](docs/screenshots/main-window.png)

> Not an official product. MoonLantern is not made by, affiliated with or endorsed by Larian Studios. Baldur's Gate 3 is a trademark of its owners.

## What it does

- **Finds your game** on its own: Steam (incl. Flatpak/Snap), Heroic, Lutris, Bottles; native or Proton.
- **Load order**: drag to reorder, double-click to turn mods on or off, select several at once.
- **Requirements**: warns about missing or misordered mods and can fix the order for you.
- **Add mods** from `.pak`, `.zip`, `.7z` or `.rar`: with the button or by dropping them on the window.
- **Profiles**: keep several load orders and switch with one click.
- **Multiplayer packs**: share your exact mods and order with your co-op group, also with friends on BG3 Mod Manager. [More below](#multiplayer).
- **Script Extender**: install and update it from the app (Proton).
- **Safe saving**: every save keeps a backup; optionally lock the order so the game can't reset it.
- **Play** button, and **updates itself** with one click, then shows what's new.

![The profile menu open: three profiles with the active one ticked, plus New, Rename and Delete](docs/screenshots/profiles.png)

![The Script Extender window: shows whether it's installed, with buttons to install, update or remove it, and the Steam launch option to copy](docs/screenshots/script-extender.png)

## Multiplayer

Everyone in a co-op game needs the same mods, in the same versions and order. A multiplayer pack makes that one file.

![The Export multiplayer pack window: the choice between load order + mod files and load order only, with a note on importing in BG3 Mod Manager](docs/screenshots/multiplayer.png)

1. **Export**: 👥 Multiplayer → Export pack…, and choose:
   - **Load order + mod files**: your friends get everything in one zip.
   - **Load order only**: a small file; your friends download the mods themselves. The `Mod list.txt` inside says which mods and versions they need.
2. **Import**:
   - **MoonLantern**: 👥 Multiplayer → Import pack…, or drop the pack on the window. It shows what will change, checks every file's exact version, and installs the pack as a new profile.
   - **BG3 Mod Manager** (Windows): **File → Import Order & Mods from Archive**. (*Import Mod…* only installs the mods, without the order.)
3. **The other way round**: MoonLantern also imports zips exported by BG3 Mod Manager.

Good to know:
- Only MoonLantern checks the exact versions; BG3 Mod Manager doesn't.
- BG3 Mod Manager's zips leave out always-loaded mods (overrides). A Windows player who uses any has to send those files separately.
- **Sharing mod files** passes other people's work along. Share packs only with your co-op group, and check each mod's permissions; many authors don't allow their files to be re-uploaded. If you're unsure, choose **Load order only** so each player downloads the mods from the original page.

## Install

You need a 64-bit Linux PC (x86_64) with Baldur's Gate 3.

1. Download `moonlantern-<version>-linux-x86_64.tar.gz` and its `.sha256` file from the [latest release](https://github.com/knixel-mods/moonlantern/releases/latest). (The "Source code" downloads that GitHub adds to every release are only for building it yourself.)
2. Optional: check the download isn't broken. In the folder with both files, run
   `sha256sum -c moonlantern-<version>-linux-x86_64.tar.gz.sha256`
   It should say `OK`. This catches a damaged or swapped file; it can't tell you who made it.
3. Unpack the `.tar.gz`.
4. Open a terminal in the unpacked folder and run `./install.sh`.
5. Start **MoonLantern** from your apps menu.

No admin rights are needed: everything goes into your own home folder. To remove it, run `./uninstall.sh`.

Prefer not to install? You can also just run `./moonlantern` from the unpacked folder: it adds itself to your apps menu with its icon.

## Good to know

- **Proton or native?** The native Linux version and the Proton version keep mods in different folders. If you switch, MoonLantern offers to copy your mods and order over.
- **Script Extender** only works with the Windows version through Proton. In Steam, set the game's launch options to
  `WINEDLLOVERRIDES="DWrite=n,b" %command% --skip-launcher`
- **"Data mismatch" warning**: Larian's launcher shows this when mods or the Script Extender are installed. It's expected. `--skip-launcher` skips that launcher.
- **Internet**: MoonLantern only talks to GitHub. When it starts, it checks for a new MoonLantern and, if the Script Extender is installed, for a new Script Extender. Turn off "Check for updates when MoonLantern starts" in Settings and it only goes online when you press a button. Downloads only happen when you press a button.
- **Where things are kept**: settings, profiles (`profiles/`) and order backups are in `~/.config/moonlantern`.

## Problems and ideas

Found a bug or have an idea? Open an [issue on GitHub](https://github.com/knixel-mods/moonlantern/issues).

Found a security problem? Please don't open a public issue; see [SECURITY.md](SECURITY.md).

## Build from source

Needs Rust (via [rustup](https://rustup.rs)):

```sh
git clone https://github.com/knixel-mods/moonlantern.git
cd moonlantern
cargo build --release    # the program: target/release/moonlantern
```

## Licence

Copyright © 2026 Knixel.

MoonLantern is free software under the **GNU General Public License, version 3 or later** (see `LICENSE`). It includes open-source libraries under their own licences, listed in `THIRD-PARTY-LICENSES.txt`.
