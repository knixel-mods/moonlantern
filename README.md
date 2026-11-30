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

- **Finds the game**: Steam (normal, Flatpak, Snap), Heroic, Lutris and Bottles. It works with both the native Linux version and the Windows version through Proton, and uses whichever one the game actually runs as.
- **Load order**: active mods on the left, in load order; installed but inactive mods on the right. Drag to reorder, double-click to turn a mod on or off. Ctrl-click or Shift-click to select several mods and move them together.
- **Requirements**: warns when a mod needs another mod that's missing, turned off or loaded below it, and can fix the order for you. Parts of the game itself (such as GustavX, CrossplayUI and PhotoMode) are recognised from your installed game, so they never show up as missing.
- **Add mods**: `.pak` files, or `.zip`, `.7z` and `.rar` downloads with `.pak` files inside. Use the button or drop the files on the window. Only the `.pak` files are kept.
- **One version per mod**: if a download contains several versions of the same mod, MoonLantern asks which one to keep.
- **Safe saving**: every save keeps a backup of the old order. You can also lock the order file so the game can't reset it.
- **Script Extender**: installs and updates it from its official release page (Windows version through Proton only).
- **Profiles**: keep several named load orders (say, "Honour run" and "Everything") and switch between them from the 👤 button. Switching writes that order to the game right away; Save order updates the active profile.
- **Saved orders**: export your load order to a file, load it again, or copy it as text to share.
- **Play** button that saves first and then starts the game through Steam.
- **Stays up to date**: checks for a new MoonLantern version when it starts, and updates itself with one click (the download is checked against its published fingerprint first). You can turn the check off in Settings.
- **Fits any window**: buttons wrap and the lists stack in narrow windows.

![The profile menu open: three profiles with the active one ticked, plus New, Rename and Delete](docs/screenshots/profiles.png)

![The Script Extender window: shows whether it's installed, with buttons to install, update or remove it, and the Steam launch option to copy](docs/screenshots/script-extender.png)

## Install

You need a 64-bit Linux PC (x86_64) with Baldur's Gate 3.

1. Download `moonlantern-<version>-linux-x86_64.tar.gz` from the [latest release](https://github.com/knixel-mods/moonlantern/releases/latest) and unpack it. (The "Source code" downloads that GitHub adds to every release are only for building it yourself.)
2. Open a terminal in the unpacked folder and run `./install.sh`.
3. Start **MoonLantern** from your apps menu.

No admin rights are needed: everything goes into your own home folder. To remove it, run `./uninstall.sh`.

Prefer not to install? You can also just run `./moonlantern` from the unpacked folder: it adds itself to your apps menu with its icon.

## Good to know

- **Proton or native?** The native Linux version and the Proton version keep mods in different folders. If you switch, MoonLantern offers to copy your mods and order over.
- **Script Extender** only works with the Windows version through Proton. In Steam, set the game's launch options to
  `WINEDLLOVERRIDES="DWrite=n,b" %command% --skip-launcher`
- **"Data mismatch" warning**: Larian's launcher shows this when mods or the Script Extender are installed. It's expected. `--skip-launcher` skips that launcher.
- **Where things are kept**: settings, profiles (`profiles/`) and order backups are in `~/.config/moonlantern`.

## Problems and ideas

Found a bug or have an idea? Open an [issue on GitHub](https://github.com/knixel-mods/moonlantern/issues).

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
