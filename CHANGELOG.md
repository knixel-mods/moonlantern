# Changelog

## v0.3.1

**Download:** `moonlantern-0.3.1-linux-x86_64.tar.gz`. MoonLantern 0.2.1 and newer offer this update by themselves.

- **Safer Script Extender install**: the download is checked against the SHA-256 fingerprint GitHub lists for it. If it doesn't match, or no fingerprint is listed, nothing is installed.
- **Damaged or tampered mods** can no longer crash MoonLantern by unpacking into gigabytes when it reads their details.
- **Offline on start**: turning off "Check for updates when MoonLantern starts" in Settings now also skips the Script Extender check, so MoonLantern makes no internet requests until you press a button.

## v0.3.0

**Download:** `moonlantern-0.3.0-linux-x86_64.tar.gz`. MoonLantern 0.2.1 and newer offer this update by themselves.

- **Multiplayer packs**: share your mods, their exact versions and the load order with your co-op group in one file, with or without the mod files. Importing checks every file and makes a new profile.
- **Works with BG3 Mod Manager**: friends on Windows can import your packs, and you can import theirs.
- **What's new**: after an update, MoonLantern shows what changed. Find it again under About.
- **Always-loaded mods** now have their own section, so a long list can't hide them.
- **Top buttons** no longer overlap in small windows.
- **Safer removing**: when the trash isn't available, MoonLantern asks before deleting a mod for good.

## v0.2.2

**Download:** `moonlantern-0.2.2-linux-x86_64.tar.gz`.

- **App icon** now shows in the app menu after installing. Installed with `./install.sh` before? Run it once more from this version's folder.

## v0.2.1

**Download:** `moonlantern-0.2.1-linux-x86_64.tar.gz`. MoonLantern 0.2.0 offers this update by itself.

- **Runs on older distros**: fixes the "GLIBC_2.44 not found" error on Bazzite, SteamOS and others. Needs glibc 2.35 or newer (Ubuntu 22.04+, Fedora 36+).

## v0.2.0

**Download:** `moonlantern-0.2.0-linux-x86_64.tar.gz`. MoonLantern 0.1.0 offers this update by itself.

- **Select several mods** with Ctrl-click or Shift-click, then drag them or use the buttons on all of them.
- **Profiles**: keep several load orders and switch with the 👤 button. Your current order becomes "Default".

## v0.1.0 — first public release

**Download:** `moonlantern-0.1.0-linux-x86_64.tar.gz` (not the "Source code" files). Unpack it and run `./install.sh`, or run `./moonlantern` directly. Needs a 64-bit Linux PC.

- Finds the game: Steam (also Flatpak and Snap), Heroic, Lutris and Bottles; native or Proton.
- Load order: drag to reorder, double-click to turn mods on or off.
- Checks requirements and can fix the order.
- Adds mods from `.pak`, `.zip`, `.7z` and `.rar`, by button or drag and drop.
- Backs up your order on every save, and can lock it so the game can't reset it.
- Installs and updates the Script Extender (Proton).
- Saves and loads order files.
- Updates itself.

Found a problem? [Open an issue](https://github.com/knixel-mods/moonlantern/issues). Check your download with `sha256sum -c moonlantern-0.1.0-linux-x86_64.tar.gz.sha256`.
