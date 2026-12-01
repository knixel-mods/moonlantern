# Changelog

## v0.2.2

**Download:** `moonlantern-0.2.2-linux-x86_64.tar.gz`.

- **App icon shows up after installing**: on many desktops (GNOME on Fedora among them) MoonLantern didn't appear in the app menu or app grid after running `./install.sh`, because the desktop couldn't find the program in `~/.local/bin`. The menu entry now points to the program's full location. **Installed with `./install.sh` before?** Run `./install.sh` from this version's folder once to fix your menu entry (the built-in updater only replaces the program, not the menu entry). Nothing else changed.

## v0.2.1

**Download:** `moonlantern-0.2.1-linux-x86_64.tar.gz`. If you already run 0.2.0, MoonLantern offers this update by itself when it starts.

- **Runs on older Linux versions**: 0.2.0 only started on very new distros (it needed glibc 2.44), so it failed on older Bazzite, SteamOS and similar systems with a "GLIBC_2.44 not found" error. This version works on any distro with glibc 2.35 or newer (Ubuntu 22.04 and later, Fedora 36 and later, current Bazzite and SteamOS). Nothing else changed.

## v0.2.0

**Download:** `moonlantern-0.2.0-linux-x86_64.tar.gz`. If you already have MoonLantern 0.1.0, it offers this update by itself when it starts (green ⬆ button).

- **Select several mods**: Ctrl-click to add or remove a mod, Shift-click to select a range, just like in a file manager. Drag the selection to move it in the load order or to turn it on or off, or use the buttons (up/down, To top, To bottom, Turn on, Turn off) on all of them at once.
- **Profiles**: keep several named load orders and switch between them from the 👤 button next to Save order. Switching writes that order to the game straight away (with the usual backup). Save order also updates the active profile. New, Rename and Delete (to the trash) are in the same menu. On first start, your current order becomes the "Default" profile. Profiles are stored in `~/.config/moonlantern/profiles/` in the same format as saved order files.

## v0.1.0 — first public release

MoonLantern is a mod manager for Baldur's Gate 3 on Linux.

**Download:** `moonlantern-0.1.0-linux-x86_64.tar.gz` (not the "Source code" files, which GitHub adds to every release for developers). Unpack it and run `./install.sh`, or just run `./moonlantern` from the unpacked folder. You need a 64-bit Linux PC (x86_64).

### What it does
- Finds the game on its own: Steam (normal, Flatpak, Snap), Heroic, Lutris and Bottles, for both the native Linux version and the Windows version through Proton.
- Shows your load order and installed mods; drag to reorder, double-click to turn mods on or off.
- Checks requirements and can fix the order for you. Parts of the game itself (GustavX, CrossplayUI, PhotoMode…) are recognised and never reported as missing.
- Adds mods from `.pak` files or `.zip`, `.7z` and `.rar` downloads, by button or by dropping them on the window.
- Asks which one to keep when a download contains several versions of the same mod.
- Backs up your old order on every save, and can lock the order file so the game can't reset it.
- Installs and updates the Script Extender (Windows version through Proton).
- Saves load orders to files and loads them again.
- Updates itself: checks for new MoonLantern versions when it starts.

### Good to know
- This is an early version. Found a problem? Please [open an issue](https://github.com/knixel-mods/moonlantern/issues).
- The `.sha256` file is the download's fingerprint. MoonLantern's updater uses it to check future downloads; you can check this one with `sha256sum -c moonlantern-0.1.0-linux-x86_64.tar.gz.sha256`.
